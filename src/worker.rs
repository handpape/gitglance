//! 백그라운드 스캔: 별도 스레드에서 저장소를 찾고 병렬로 읽어서 결과를 하나씩 채널로 보낸다.
//! UI 스레드는 채널만 비우므로 렌더가 막히지 않는다.

use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::Sender,
        Arc,
    },
    thread,
    time::Instant,
};

use crate::{
    action::Action,
    app::{Job, StashItem, HISTORY_LIMIT},
    scan::{
        detail::DiffLine,
        repo::{CommitInfo, RepoInfo},
    },
};

/// 저장소 경로 목록을 찾는 함수
pub type DiscoverFn = dyn Fn() -> Vec<PathBuf> + Send + Sync;
/// 저장소 하나를 읽는 함수 (실패해도 패닉하지 않고 `error` 를 채워 돌려준다)
pub type CollectFn = dyn Fn(&Path) -> RepoInfo + Send + Sync;

/// 저장소 하나를 상세 정보까지 읽는 함수
pub type LoadDetailFn = dyn Fn(&Path) -> Result<RepoInfo, String> + Send + Sync;
/// (저장소, 파일, staged) → diff 줄
pub type DiffFn = dyn Fn(&Path, &str, bool) -> Result<Vec<DiffLine>, String> + Send + Sync;
/// (저장소, 파일, 지금 staged 인지) → stage 토글
pub type ToggleFn = dyn Fn(&Path, &str, bool) -> Result<(), String> + Send + Sync;

/// 저장소 하나 fetch
pub type FetchFn = dyn Fn(&Path) -> Result<(), String> + Send + Sync;
/// (저장소, 브랜치, upstream 있는지) → push
pub type PushFn = dyn Fn(&Path, &str, bool) -> Result<(), String> + Send + Sync;
/// (저장소, 브랜치) → `git branch -d`
pub type DeleteBranchFn = dyn Fn(&Path, &str) -> Result<(), String> + Send + Sync;
/// (저장소, 파일, untracked 인지) → 변경 버리기
pub type DiscardFn = dyn Fn(&Path, &str, bool) -> Result<(), String> + Send + Sync;
/// 저장소 하나 `git pull --ff-only`
pub type PullFn = dyn Fn(&Path) -> Result<(), String> + Send + Sync;

/// (저장소, 메시지) → 새 커밋 해시
pub type CommitFn = dyn Fn(&Path, &str) -> Result<String, String> + Send + Sync;
/// 최근 커밋 목록
pub type HistoryFn = dyn Fn(&Path, usize) -> Result<Vec<CommitInfo>, String> + Send + Sync;
/// stash 목록
pub type StashListFn = dyn Fn(&Path) -> Result<Vec<StashItem>, String> + Send + Sync;
/// (저장소, stash index) → diff
pub type StashDiffFn = dyn Fn(&Path, usize) -> Result<Vec<DiffLine>, String> + Send + Sync;

/// 백그라운드 일에 필요한 함수 묶음. 실제 git 과 데모·테스트용 가짜를 갈아 끼울 수 있게.
#[derive(Clone)]
pub struct Scanner {
    pub discover: Arc<DiscoverFn>,
    pub collect: Arc<CollectFn>,
    pub load_detail: Arc<LoadDetailFn>,
    pub diff: Arc<DiffFn>,
    pub toggle: Arc<ToggleFn>,
    pub fetch: Arc<FetchFn>,
    pub push: Arc<PushFn>,
    pub delete_branch: Arc<DeleteBranchFn>,
    /// fetch all 동시 실행 수
    pub fetch_concurrency: usize,
    pub commit: Arc<CommitFn>,
    pub history: Arc<HistoryFn>,
    pub stash_list: Arc<StashListFn>,
    pub stash_diff: Arc<StashDiffFn>,
    pub discard: Arc<DiscardFn>,
    pub pull: Arc<PullFn>,
}

/// 쓰기 작업 뒤 행을 새로 읽는다: 상세 정보까지 되면 그걸로, 아니면 기본 수집.
fn reread(scanner: &Scanner, path: &Path) -> Box<RepoInfo> {
    Box::new((scanner.load_detail)(path).unwrap_or_else(|_| (scanner.collect)(path)))
}

/// `items` 를 최대 `n` 개 스레드로 나눠 처리
fn pool<T: Sync>(items: &[T], n: usize, work: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    thread::scope(|s| {
        for _ in 0..n.clamp(1, items.len().max(1)) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(i) else { break };
                work(item);
            });
        }
    });
}

/// App 이 쌓은 일 하나를 스레드에서 실행하고 결과를 Action 으로 보낸다.
pub fn spawn_job(job: Job, scanner: Scanner, tx: Sender<Action>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let load = |path: PathBuf| Action::DetailLoaded {
            result: (scanner.load_detail)(&path).map(Box::new),
            path,
        };
        match job {
            Job::LoadDetail(path) => {
                let _ = tx.send(load(path));
            }
            Job::LoadDiff { repo, file, staged } => {
                let result = (scanner.diff)(&repo, &file, staged);
                let _ = tx.send(Action::DiffLoaded {
                    repo,
                    file,
                    staged,
                    result,
                });
            }
            Job::FetchAll(paths) => {
                let started = Instant::now();
                pool(&paths, scanner.fetch_concurrency, |path| {
                    let result = (scanner.fetch)(path);
                    let info = Box::new((scanner.collect)(path));
                    let _ = tx.send(Action::FetchDone {
                        path: path.clone(),
                        result,
                        info,
                    });
                });
                let _ = tx.send(Action::FetchAllDone {
                    millis: started.elapsed().as_millis() as u64,
                });
            }
            Job::Push {
                repo,
                branch,
                has_upstream,
            } => {
                let result = (scanner.push)(&repo, &branch, has_upstream);
                let info = reread(&scanner, &repo);
                let _ = tx.send(Action::PushDone {
                    repo,
                    branch,
                    result,
                    info,
                });
            }
            Job::DeleteBranches { repo, names } => {
                let results = names
                    .into_iter()
                    .map(|n| {
                        let r = (scanner.delete_branch)(&repo, &n);
                        (n, r)
                    })
                    .collect();
                let info = reread(&scanner, &repo);
                let _ = tx.send(Action::BranchesDeleted {
                    repo,
                    results,
                    info,
                });
            }
            Job::Commit { repo, message } => {
                let result = (scanner.commit)(&repo, &message).map(|id| {
                    let first = message.lines().next().unwrap_or_default();
                    format!("committed {id} {first}")
                });
                let info = reread(&scanner, &repo);
                let _ = tx.send(Action::CommitDone { repo, result, info });
            }
            Job::LoadHistory(repo) => {
                let result = (scanner.history)(&repo, HISTORY_LIMIT);
                let _ = tx.send(Action::HistoryLoaded { repo, result });
            }
            Job::LoadStashes(repo) => {
                let result = (scanner.stash_list)(&repo);
                let _ = tx.send(Action::StashesLoaded { repo, result });
            }
            Job::LoadStashDiff { repo, index } => {
                let result = (scanner.stash_diff)(&repo, index);
                let _ = tx.send(Action::StashDiffLoaded {
                    repo,
                    index,
                    result,
                });
            }
            Job::RefreshRepo(repo) => {
                let _ = tx.send(Action::RepoRefreshed(Box::new((scanner.collect)(&repo))));
            }
            Job::Discard {
                repo,
                file,
                untracked,
            } => {
                let result = (scanner.discard)(&repo, &file, untracked);
                let _ = tx.send(Action::DiscardDone {
                    repo: repo.clone(),
                    file,
                    result,
                });
                let _ = tx.send(load(repo));
            }
            Job::Pull(repo) => {
                let result = (scanner.pull)(&repo);
                let info = reread(&scanner, &repo);
                let _ = tx.send(Action::PullDone { repo, result, info });
            }
            Job::ToggleStage { repo, file, staged } => {
                if let Err(message) = (scanner.toggle)(&repo, &file, staged) {
                    let _ = tx.send(Action::JobFailed {
                        repo: repo.clone(),
                        message,
                    });
                }
                // 성공·실패와 상관없이 목록을 새로 읽는다
                let _ = tx.send(load(repo));
            }
        }
    })
}

/// 스캔을 백그라운드로 시작한다. 보내는 순서: `ScanStarted` → `RepoScanned` × N → `ScanFinished`.
/// 받는 쪽이 사라지면 조용히 멈춘다.
pub fn spawn_scan(scanner: Scanner, tx: Sender<Action>) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let started = Instant::now();
        let paths = (scanner.discover)();
        if tx.send(Action::ScanStarted { total: paths.len() }).is_err() {
            return;
        }
        let threads = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(paths.len().max(1));
        let next = AtomicUsize::new(0);
        thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = paths.get(i) else { break };
                    let info = (scanner.collect)(path);
                    if tx.send(Action::RepoScanned(Box::new(info))).is_err() {
                        break;
                    }
                });
            }
        });
        let _ = tx.send(Action::ScanFinished {
            millis: started.elapsed().as_millis() as u64,
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn fake(discover: Arc<DiscoverFn>) -> Scanner {
        Scanner {
            discover,
            collect: Arc::new(|p: &Path| RepoInfo {
                name: p.display().to_string(),
                path: p.to_path_buf(),
                ..Default::default()
            }),
            load_detail: Arc::new(|p: &Path| {
                Ok(RepoInfo {
                    path: p.to_path_buf(),
                    activity_14d: Some(vec![0; 14]),
                    ..Default::default()
                })
            }),
            diff: Arc::new(|_: &Path, _: &str, _: bool| Ok(Vec::new())),
            toggle: Arc::new(|_: &Path, _: &str, _: bool| Err("nope".into())),
            fetch: Arc::new(|p: &Path| {
                if p.ends_with("bad") {
                    Err("could not read from remote".into())
                } else {
                    Ok(())
                }
            }),
            push: Arc::new(|_: &Path, _: &str, _: bool| Ok(())),
            delete_branch: Arc::new(|_: &Path, b: &str| {
                if b == "keep" {
                    Err("not fully merged".into())
                } else {
                    Ok(())
                }
            }),
            fetch_concurrency: 2,
            commit: Arc::new(|_: &Path, _: &str| Ok("abc1234".into())),
            history: Arc::new(|_: &Path, _: usize| Ok(Vec::new())),
            stash_list: Arc::new(|_: &Path| Ok(Vec::new())),
            stash_diff: Arc::new(|_: &Path, _: usize| Ok(Vec::new())),
            discard: Arc::new(|_: &Path, f: &str, _: bool| {
                if f == "gone.txt" {
                    Err("gone.txt has no unstaged changes".into())
                } else {
                    Ok(())
                }
            }),
            pull: Arc::new(|p: &Path| {
                if p.ends_with("diverged") {
                    Err("Not possible to fast-forward, aborting.".into())
                } else {
                    Ok(())
                }
            }),
        }
    }

    #[test]
    fn discard_reports_then_reloads() {
        let (tx, rx) = mpsc::channel();
        let job = Job::Discard {
            repo: "/r".into(),
            file: "gone.txt".into(),
            untracked: false,
        };
        spawn_job(job, fake(Arc::new(Vec::new)), tx).join().unwrap();
        let msgs: Vec<Action> = rx.try_iter().collect();
        assert!(
            matches!(&msgs[0], Action::DiscardDone { file, result: Err(_), .. } if file == "gone.txt")
        );
        assert!(matches!(&msgs[1], Action::DetailLoaded { .. }));
    }

    #[test]
    fn pull_reports_result_with_reread_info() {
        let (tx, rx) = mpsc::channel();
        spawn_job(
            Job::Pull("/x/diverged".into()),
            fake(Arc::new(Vec::new)),
            tx,
        )
        .join()
        .unwrap();
        let msgs: Vec<Action> = rx.try_iter().collect();
        assert!(
            matches!(&msgs[0], Action::PullDone { result: Err(e), .. } if e.contains("fast-forward"))
        );
    }

    #[test]
    fn commit_reports_hash_and_first_line() {
        let (tx, rx) = mpsc::channel();
        let job = Job::Commit {
            repo: "/r".into(),
            message: "feat: x\n\nbody".into(),
        };
        spawn_job(job, fake(Arc::new(Vec::new)), tx).join().unwrap();
        let msgs: Vec<Action> = rx.try_iter().collect();
        assert!(
            matches!(&msgs[0], Action::CommitDone { result: Ok(m), .. } if m == "committed abc1234 feat: x")
        );
    }

    #[test]
    fn fetch_all_reports_each_then_done() {
        let (tx, rx) = mpsc::channel();
        let job = Job::FetchAll(vec!["/a".into(), "/bad".into(), "/c".into()]);
        spawn_job(job, fake(Arc::new(Vec::new)), tx).join().unwrap();
        let msgs: Vec<Action> = rx.try_iter().collect();
        assert_eq!(msgs.len(), 4);
        let failed = msgs
            .iter()
            .filter(|m| matches!(m, Action::FetchDone { result: Err(_), .. }))
            .count();
        assert_eq!(failed, 1);
        assert!(matches!(msgs[3], Action::FetchAllDone { .. }));
    }

    #[test]
    fn delete_branches_reports_per_branch() {
        let (tx, rx) = mpsc::channel();
        let job = Job::DeleteBranches {
            repo: "/r".into(),
            names: vec!["done".into(), "keep".into()],
        };
        spawn_job(job, fake(Arc::new(Vec::new)), tx).join().unwrap();
        let msgs: Vec<Action> = rx.try_iter().collect();
        let Action::BranchesDeleted { results, .. } = &msgs[0] else {
            panic!("{msgs:?}")
        };
        assert!(results[0].1.is_ok());
        assert_eq!(results[1].1.as_ref().unwrap_err(), "not fully merged");
    }

    #[test]
    fn failed_toggle_reports_then_reloads() {
        let (tx, rx) = mpsc::channel();
        let job = Job::ToggleStage {
            repo: "/r".into(),
            file: "a".into(),
            staged: false,
        };
        spawn_job(job, fake(Arc::new(Vec::new)), tx).join().unwrap();
        let msgs: Vec<Action> = rx.try_iter().collect();
        assert!(matches!(&msgs[0], Action::JobFailed { message, .. } if message == "nope"));
        assert!(matches!(
            &msgs[1],
            Action::DetailLoaded { result: Ok(_), .. }
        ));
    }

    #[test]
    fn sends_started_each_repo_then_finished() {
        let scanner = fake(Arc::new(|| {
            (0..10).map(|i| PathBuf::from(format!("/r{i}"))).collect()
        }));
        let (tx, rx) = mpsc::channel();
        spawn_scan(scanner, tx).join().unwrap();
        let msgs: Vec<Action> = rx.try_iter().collect();
        assert_eq!(msgs.first(), Some(&Action::ScanStarted { total: 10 }));
        assert!(matches!(msgs.last(), Some(Action::ScanFinished { .. })));
        let mut names: Vec<String> = msgs
            .iter()
            .filter_map(|m| match m {
                Action::RepoScanned(r) => Some(r.name.clone()),
                _ => None,
            })
            .collect();
        names.sort();
        assert_eq!(names.len(), 10);
        assert_eq!(names[0], "/r0");
    }

    #[test]
    fn empty_discovery_still_finishes() {
        let scanner = fake(Arc::new(Vec::new));
        let (tx, rx) = mpsc::channel();
        spawn_scan(scanner, tx).join().unwrap();
        let msgs: Vec<Action> = rx.try_iter().collect();
        assert_eq!(msgs.len(), 2);
    }
}
