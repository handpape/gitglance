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
    app::Job,
    scan::{detail::DiffLine, repo::RepoInfo},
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

/// 백그라운드 일에 필요한 함수 묶음. 실제 git 과 데모·테스트용 가짜를 갈아 끼울 수 있게.
#[derive(Clone)]
pub struct Scanner {
    pub discover: Arc<DiscoverFn>,
    pub collect: Arc<CollectFn>,
    pub load_detail: Arc<LoadDetailFn>,
    pub diff: Arc<DiffFn>,
    pub toggle: Arc<ToggleFn>,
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
        }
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
