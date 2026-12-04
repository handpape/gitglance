//! 파일 감시: 저장소 폴더를 `notify`(macOS 는 FSEvents)로 지켜보다가, 상태가 바뀐 저장소의 루트 경로를 알린다.
//!
//! 흐름: notify 콜백(FSEvents 스레드)에서 이벤트 경로 → 저장소 루트로 바꾸고 잡음을 거른 뒤 채널로 보냄 →
//! 디바운스 스레드가 저장소별로 모아 두었다가 잠잠해지면(`QUIET`) `on_change` 를 한 번 부른다.

// 6단계 연결 때 지운다
#![allow(dead_code)]

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, RecvTimeoutError},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{anyhow, Result};
use notify::{Event, EventKind, PathOp, RecommendedWatcher, Watcher};

/// 마지막 변경 뒤 이만큼 조용하면 알린다
const QUIET: Duration = Duration::from_millis(300);
/// 변경이 계속 이어져도(빌드 등) 이 시간이 지나면 한 번은 알린다
const MAX_WAIT: Duration = Duration::from_secs(2);

/// 감시 중인 저장소 하나
struct Watched {
    /// 호출자가 넘긴 경로 (알릴 때 이걸 그대로 돌려준다)
    root: PathBuf,
    /// 이 저장소의 .gitignore 판단용. 처음 필요할 때 연다 (열기 실패 → None, 그러면 무시 규칙 없이 처리)
    repo: Option<Option<git2::Repository>>,
}

/// 콜백 스레드·디바운스 스레드·`set_repos` 가 같이 보는 상태
#[derive(Default)]
struct Shared {
    /// 정규화한 루트(FSEvents 가 주는 형태, 예: /private/var/…) → 저장소
    repos: HashMap<PathBuf, Watched>,
}

impl Shared {
    /// 이벤트 경로가 속한 저장소의 정규화 루트 — 가장 긴 접두 경로
    fn owner(&self, path: &Path) -> Option<&Path> {
        self.repos
            .keys()
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.as_os_str().len())
            .map(PathBuf::as_path)
    }

    /// 이 경로 변경이 저장소 상태를 바꿀 수 있으면 알릴 루트(호출자 경로)를 돌려준다.
    fn classify(&mut self, path: &Path) -> Option<PathBuf> {
        let key = self.owner(path)?.to_path_buf();
        let rel = path.strip_prefix(&key).ok()?;
        let mut parts = rel.components();
        let first = parts.next()?; // 루트 폴더 자체의 이벤트는 잡음
        if first.as_os_str() == ".git" {
            return is_git_state(parts.as_path()).then(|| self.repos[&key].root.clone());
        }
        let watched = self.repos.get_mut(&key)?;
        let repo = watched
            .repo
            .get_or_insert_with(|| git2::Repository::open(&key).ok());
        if let Some(repo) = repo {
            // 경로가 지워졌어도 규칙만 보고 판단한다 (상위 폴더 규칙도 반영됨)
            if repo.status_should_ignore(rel).unwrap_or(false) {
                return None;
            }
        }
        Some(watched.root.clone())
    }
}

/// `.git` 아래 상대 경로가 저장소 상태 변화(브랜치·index·ref 등)인지.
/// objects/, *.lock, logs/HEAD 외의 로그, hooks 등은 잡음.
fn is_git_state(rel: &Path) -> bool {
    let s = rel.to_string_lossy();
    if s.ends_with(".lock") {
        return false;
    }
    matches!(
        s.as_ref(),
        "HEAD"
            | "index"
            | "packed-refs"
            | "FETCH_HEAD"
            | "ORIG_HEAD"
            | "MERGE_HEAD"
            | "CHERRY_PICK_HEAD"
            | "REVERT_HEAD"
            | "logs/HEAD"
    ) || rel.starts_with("refs")
}

/// 저장소들을 감시하다가, 변경이 잠잠해지면(디바운스 ~300ms) 바뀐 저장소의 루트 경로를 on_change 로 하나씩 알린다.
/// 같은 저장소의 연속 변경은 한 번으로 합친다. on_change 는 감시 스레드에서 불린다.
pub struct RepoWatcher {
    watcher: RecommendedWatcher,
    shared: Arc<Mutex<Shared>>,
}

impl RepoWatcher {
    pub fn new(on_change: impl Fn(PathBuf) + Send + 'static) -> Result<Self> {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (tx, rx) = mpsc::channel::<PathBuf>();

        let cb_shared = Arc::clone(&shared);
        let watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            // 감시 에러(이벤트 유실 등)는 알릴 저장소를 모르니 버린다 — 주기 재스캔이 보완
            let Ok(event) = res else { return };
            if matches!(event.kind, EventKind::Access(_)) {
                return;
            }
            let Ok(mut state) = cb_shared.lock() else {
                return;
            };
            for path in &event.paths {
                if let Some(root) = state.classify(path) {
                    let _ = tx.send(root);
                }
            }
        })?;

        // 디바운스 스레드. watcher 가 drop 되면 콜백의 tx 도 사라져서 끝난다.
        let deb_shared = Arc::clone(&shared);
        thread::Builder::new()
            .name("gitglance-watch".into())
            .spawn(move || debounce(rx, deb_shared, on_change))?;

        Ok(Self { watcher, shared })
    }

    /// 감시 대상 저장소 목록을 통째로 바꾼다 (빠진 것은 감시 해제, 새 것은 추가). 스캔이 끝날 때마다 불린다.
    /// 저장소 하나의 감시 실패(없는 경로, 권한 등)는 건너뛴다. 감시 자체를 못 하면 Err.
    pub fn set_repos(&mut self, repos: &[PathBuf]) -> Result<()> {
        // 정규화 루트 → 호출자 경로. 정규화 실패(없는 경로 등)는 건너뜀.
        let wanted: HashMap<PathBuf, PathBuf> = repos
            .iter()
            .filter_map(|p| Some((p.canonicalize().ok()?, p.clone())))
            .collect();
        let current: HashSet<PathBuf> = self.lock().repos.keys().cloned().collect();

        let mut ops: Vec<PathOp> = current
            .iter()
            .filter(|k| !wanted.contains_key(*k))
            .map(PathOp::unwatch)
            .collect();
        ops.extend(
            wanted
                .keys()
                .filter(|k| !current.contains(*k))
                .map(PathOp::watch_recursive),
        );

        // 빠진 것은 바로 목록에서 뺀다 (감시 해제 전후에 온 이벤트도 알리지 않게)
        self.lock().repos.retain(|k, _| wanted.contains_key(k));

        // 한 번에 적용 (FSEvents 는 스트림을 한 번만 다시 만든다). 실패한 저장소만 빼고 이어서.
        let mut failed: HashSet<PathBuf> = HashSet::new();
        while !ops.is_empty() {
            match self.watcher.update_paths(std::mem::take(&mut ops)) {
                Ok(()) => break,
                Err(e) => {
                    let Some(origin) = e.origin else {
                        return Err(anyhow!("file watcher failed: {}", e.source));
                    };
                    if let PathOp::Watch(path, _) = origin {
                        failed.insert(path);
                    }
                    ops = e.remaining;
                }
            }
        }

        let mut state = self.lock();
        for (key, root) in wanted {
            if failed.contains(&key) {
                continue;
            }
            state
                .repos
                .entry(key)
                .and_modify(|w| w.root = root.clone())
                .or_insert(Watched { root, repo: None });
        }
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        // 콜백이 패닉해도 감시는 계속되게 독(poison)은 무시
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// 저장소별로 첫 변경·마지막 변경 시각을 들고 있다가, 잠잠해지거나 너무 오래 쌓이면 알린다.
fn debounce(rx: mpsc::Receiver<PathBuf>, shared: Arc<Mutex<Shared>>, on_change: impl Fn(PathBuf)) {
    // 호출자 경로 → (처음, 마지막)
    let mut pending: HashMap<PathBuf, (Instant, Instant)> = HashMap::new();
    loop {
        let timeout = pending
            .values()
            .map(|&(first, last)| (last + QUIET).min(first + MAX_WAIT))
            .min()
            .map(|due| due.saturating_duration_since(Instant::now()));
        let got = match timeout {
            Some(t) => rx.recv_timeout(t),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match got {
            Ok(root) => {
                let now = Instant::now();
                pending
                    .entry(root)
                    .and_modify(|(_, last)| *last = now)
                    .or_insert((now, now));
                continue;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }

        let now = Instant::now();
        let due: Vec<PathBuf> = pending
            .iter()
            .filter(|(_, &(first, last))| now >= last + QUIET || now >= first + MAX_WAIT)
            .map(|(root, _)| root.clone())
            .collect();
        for root in due {
            pending.remove(&root);
            // 그 사이 감시 목록에서 빠졌으면 알리지 않는다
            let still = shared
                .lock()
                .map(|s| s.repos.values().any(|w| w.root == root))
                .unwrap_or(false);
            if still {
                on_change(root);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::mpsc::Receiver};

    /// 첫 알림을 기다리는 시간 (FSEvents 지연 고려해 넉넉히)
    const WAIT: Duration = Duration::from_secs(10);
    /// "알림 없음"을 확인할 때 지켜보는 시간 (디바운스 300ms + FSEvents 지연보다 충분히 길게)
    const SILENCE: Duration = Duration::from_millis(1500);

    /// 커밋 하나 있는 임시 저장소
    fn repo() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_path_buf();
        let repo = git2::Repository::init(&path).unwrap();
        fs::write(path.join("a.txt"), "a\n").unwrap();
        fs::write(path.join(".gitignore"), "target/\n").unwrap();
        fs::create_dir(path.join("target")).unwrap();
        fs::write(path.join("target/out"), "0").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("a.txt")).unwrap();
        index.add_path(Path::new(".gitignore")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("t", "t@t").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
            .unwrap();
        (dir, path)
    }

    /// 감시를 시작하고, 준비 과정에서 생긴 이벤트가 지나가도록 조용해질 때까지 비운다
    fn watch(repos: &[PathBuf]) -> (RepoWatcher, Receiver<PathBuf>) {
        let (tx, rx) = mpsc::channel();
        let mut w = RepoWatcher::new(move |p| {
            let _ = tx.send(p);
        })
        .unwrap();
        w.set_repos(repos).unwrap();
        thread::sleep(Duration::from_millis(500));
        while rx.recv_timeout(SILENCE).is_ok() {}
        (w, rx)
    }

    fn expect_once(rx: &Receiver<PathBuf>, path: &Path) {
        let got = rx.recv_timeout(WAIT).expect("no change notification");
        assert_eq!(got, path);
        assert_eq!(rx.recv_timeout(SILENCE).ok(), None, "notified twice");
    }

    fn expect_none(rx: &Receiver<PathBuf>) {
        assert_eq!(rx.recv_timeout(SILENCE).ok(), None);
    }

    #[test]
    fn worktree_edit_notifies_once() {
        let (_d, path) = repo();
        let (_w, rx) = watch(std::slice::from_ref(&path));
        fs::write(path.join("a.txt"), "changed\n").unwrap();
        expect_once(&rx, &path);
    }

    #[test]
    fn rapid_edits_coalesce() {
        let (_d, path) = repo();
        let (_w, rx) = watch(std::slice::from_ref(&path));
        for i in 0..5 {
            fs::write(path.join("a.txt"), format!("{i}\n")).unwrap();
            fs::write(path.join(format!("new{i}.txt")), "x").unwrap();
            thread::sleep(Duration::from_millis(40));
        }
        expect_once(&rx, &path);
    }

    #[test]
    fn index_change_notifies() {
        let (_d, path) = repo();
        fs::write(path.join("b.txt"), "b\n").unwrap();
        let (_w, rx) = watch(std::slice::from_ref(&path));
        let repo = git2::Repository::open(&path).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("b.txt")).unwrap();
        index.write().unwrap();
        expect_once(&rx, &path);
    }

    #[test]
    fn ignored_paths_are_silent() {
        let (_d, path) = repo();
        let (_w, rx) = watch(std::slice::from_ref(&path));
        fs::write(path.join("target/out"), "1").unwrap();
        fs::create_dir_all(path.join("target/debug/deep")).unwrap();
        fs::write(path.join("target/debug/deep/x"), "1").unwrap();
        expect_none(&rx);
        // 감시가 살아 있었음을 확인
        fs::write(path.join("a.txt"), "after\n").unwrap();
        expect_once(&rx, &path);
    }

    #[test]
    fn objects_only_is_silent() {
        let (_d, path) = repo();
        let (_w, rx) = watch(std::slice::from_ref(&path));
        let repo = git2::Repository::open(&path).unwrap();
        repo.blob(b"loose object only").unwrap();
        fs::write(path.join(".git/description"), "noise").unwrap();
        fs::write(path.join(".git/index.lock"), "noise").unwrap();
        fs::remove_file(path.join(".git/index.lock")).unwrap();
        expect_none(&rx);
        fs::write(path.join("a.txt"), "after\n").unwrap();
        expect_once(&rx, &path);
    }

    #[test]
    fn removed_repo_is_silent() {
        let (_d1, one) = repo();
        let (_d2, two) = repo();
        let (mut w, rx) = watch(&[one.clone(), two.clone()]);
        w.set_repos(std::slice::from_ref(&two)).unwrap();
        thread::sleep(Duration::from_millis(300));
        fs::write(one.join("a.txt"), "changed\n").unwrap();
        expect_none(&rx);
        fs::write(two.join("a.txt"), "changed\n").unwrap();
        expect_once(&rx, &two);
    }

    #[test]
    fn two_repos_report_their_own_path() {
        let (_d1, one) = repo();
        let (_d2, two) = repo();
        let (_w, rx) = watch(&[one.clone(), two.clone()]);
        fs::write(one.join("a.txt"), "1\n").unwrap();
        expect_once(&rx, &one);
        fs::write(two.join("a.txt"), "2\n").unwrap();
        expect_once(&rx, &two);
    }

    #[test]
    fn missing_repo_is_skipped() {
        let (_d, path) = repo();
        let missing = path.join("does-not-exist");
        let (_w, rx) = watch(&[missing, path.clone()]);
        fs::write(path.join("a.txt"), "changed\n").unwrap();
        expect_once(&rx, &path);
    }

    #[test]
    fn git_state_paths() {
        for p in [
            "HEAD",
            "index",
            "refs/heads/main",
            "packed-refs",
            "logs/HEAD",
        ] {
            assert!(is_git_state(Path::new(p)), "{p}");
        }
        for p in [
            "objects/ab/cdef",
            "index.lock",
            "refs/heads/main.lock",
            "logs/refs/heads/main",
            "description",
            "hooks/pre-commit",
        ] {
            assert!(!is_git_state(Path::new(p)), "{p}");
        }
    }

    #[test]
    fn longest_prefix_wins() {
        let mut s = Shared::default();
        for root in ["/r/outer", "/r/outer/inner"] {
            s.repos.insert(
                PathBuf::from(root),
                Watched {
                    root: PathBuf::from(root),
                    repo: Some(None),
                },
            );
        }
        assert_eq!(
            s.classify(Path::new("/r/outer/inner/x")),
            Some(PathBuf::from("/r/outer/inner"))
        );
        assert_eq!(
            s.classify(Path::new("/r/outer/y")),
            Some(PathBuf::from("/r/outer"))
        );
        assert_eq!(s.classify(Path::new("/r/outerx/y")), None);
    }
}
