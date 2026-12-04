//! git 네트워크·쓰기 작업 (fetch, push, branch -d) 을 `git` CLI subprocess 로 실행한다.
//!
//! 사용자의 SSH 키·credential helper 를 그대로 쓰려고 git2 대신 CLI 를 부른다.
//! 이 함수들은 오래 걸릴 수 있으므로 worker 스레드에서만 부른다 (UI 스레드 금지).
//! 쓰기 작업(push, branch 삭제)은 UI 의 확인 팝업을 거친 뒤에만 호출해야 한다.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;

use crate::scan::repo::RepoInfo;

/// git 명령 하나의 최대 실행 시간.
pub const GIT_TIMEOUT: Duration = Duration::from_secs(60);

/// 프로세스가 끝났는지 확인하는 간격.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// 프로세스가 끝난 뒤 출력 읽기 스레드를 기다리는 최대 시간.
/// (손자 프로세스가 파이프를 계속 쥐고 있어도 여기서 멈추지 않게)
const READER_GRACE: Duration = Duration::from_millis(500);

/// 삭제 후보에서 항상 빼는 브랜치 이름.
const PROTECTED_BRANCHES: [&str; 2] = ["main", "master"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitOutput {
    pub success: bool,
    pub timed_out: bool,
    /// 종료 코드. 시그널로 죽었거나 타임아웃이면 None.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl GitOutput {
    /// 실패 원인 한 줄: stderr 의 첫 비어 있지 않은 줄(앞의 "fatal: "/"error: " 제거),
    /// 타임아웃이면 "timed out after 60s", 없으면 "git exited with <code>".
    pub fn error_line(&self) -> String {
        if self.timed_out {
            return format!("timed out after {}s", GIT_TIMEOUT.as_secs());
        }
        if let Some(line) = self.stderr.lines().map(str::trim).find(|l| !l.is_empty()) {
            let line = line
                .strip_prefix("fatal: ")
                .or_else(|| line.strip_prefix("error: "))
                .unwrap_or(line);
            return line.to_string();
        }
        match self.code {
            Some(code) => format!("git exited with {code}"),
            None => "git was killed by a signal".to_string(),
        }
    }
}

/// `git -C <repo> <args>` 실행.
///
/// - `GIT_TERMINAL_PROMPT=0`: https 인증 프롬프트로 멈추지 않게.
/// - `LC_ALL=C`: git 메시지를 영어로 (사용자 로캘이 한국어 등이어도).
/// - stdin 은 null, 새 세션(setsid)에서 실행 — 제어 터미널이 없어 ssh 도 /dev/tty 로
///   암호를 묻지 못하고 바로 실패한다 (TUI 화면을 덮지 않게).
/// - stdout/stderr 는 스레드로 읽는다 (파이프가 차서 멈추지 않게).
/// - `timeout` 이 지나면 프로세스 그룹 전체(ssh, alias 의 셸 등 포함)를 kill 하고 `timed_out=true`.
///
/// git 실행 자체가 실패할 때(git 이 없음 등)만 Err.
pub fn run_git(repo: &Path, args: &[&str], timeout: Duration) -> anyhow::Result<GitOutput> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(repo)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        // 메시지를 영어로 고정 (Log 는 영어 UI, "fatal: " 접두어 제거도 영어 기준)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // SAFETY: setsid 는 async-signal-safe 하고 fork 뒤 메모리를 건드리지 않는다.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = cmd
        .spawn()
        .with_context(|| format!("failed to run git in {}", repo.display()))?;

    let stdout_rx = spawn_reader(child.stdout.take());
    let stderr_rx = spawn_reader(child.stderr.take());

    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait().context("failed to wait for git")? {
            break Some(status);
        }
        if Instant::now() >= deadline {
            timed_out = true;
            kill_group(child.id());
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        thread::sleep(POLL_INTERVAL);
    };

    let stdout = stdout_rx.recv_timeout(READER_GRACE).unwrap_or_default();
    let stderr = stderr_rx.recv_timeout(READER_GRACE).unwrap_or_default();

    Ok(GitOutput {
        success: !timed_out && status.is_some_and(|s| s.success()),
        timed_out,
        code: status.and_then(|s| s.code()),
        stdout,
        stderr,
    })
}

/// 파이프 하나를 끝까지 읽어 문자열로 보내는 스레드.
fn spawn_reader<R: Read + Send + 'static>(pipe: Option<R>) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
    });
    rx
}

/// setsid 로 만든 프로세스 그룹(pgid = pid) 전체에 SIGKILL.
fn kill_group(pid: u32) {
    if let Ok(pid) = libc::pid_t::try_from(pid) {
        // SAFETY: 단순 시스템 콜. 실패(이미 끝남)는 무시한다.
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
        }
    }
}

/// `git fetch --prune --quiet`
pub fn fetch(repo: &Path) -> anyhow::Result<GitOutput> {
    run_git(repo, &["fetch", "--prune", "--quiet"], GIT_TIMEOUT)
}

/// upstream 있으면 `git push`, 없으면 `git push -u origin <branch>`
pub fn push(repo: &Path, branch: &str, has_upstream: bool) -> anyhow::Result<GitOutput> {
    if has_upstream {
        run_git(repo, &["push"], GIT_TIMEOUT)
    } else {
        run_git(repo, &["push", "-u", "origin", branch], GIT_TIMEOUT)
    }
}

/// `git pull --ff-only --no-rebase --quiet` — 병합·rebase 는 하지 않는다 (사용자의 `pull.rebase`
/// 설정과 상관없이). fast-forward 가 안 되면 실패.
pub fn pull(repo: &Path) -> anyhow::Result<GitOutput> {
    run_git(
        repo,
        &["pull", "--ff-only", "--no-rebase", "--quiet"],
        GIT_TIMEOUT,
    )
}

/// `git branch -d <name>` (병합 안 된 브랜치는 git 이 거부 — -D 는 쓰지 않는다)
pub fn delete_branch(repo: &Path, name: &str) -> anyhow::Result<GitOutput> {
    run_git(repo, &["branch", "-d", "--", name], GIT_TIMEOUT)
}

/// SPEC 5장: 현재 브랜치에 병합된 로컬 브랜치 중 main/master/현재 브랜치를 뺀 이름 목록.
pub fn deletable_branches(info: &RepoInfo) -> Vec<String> {
    info.branches
        .iter()
        .filter(|b| b.merged && !b.is_head)
        .filter(|b| !PROTECTED_BRANCHES.contains(&b.name.as_str()))
        .filter(|b| b.name != info.branch)
        .map(|b| b.name.clone())
        .collect()
}

/// 여러 저장소를 최대 `concurrency` 개씩 동시에 fetch.
/// 저장소 하나 끝날 때마다 `on_done(경로, 결과)` 호출 (호출 스레드는 아무거나). 모두 끝나면 반환.
// 앱은 worker 의 풀로 fetch 를 돌린다 (데모·테스트에서 fetch 함수를 바꿔 끼우려고). 이 함수는 단독 사용·테스트용.
#[cfg_attr(not(test), allow(dead_code))]
pub fn fetch_many(
    repos: &[PathBuf],
    concurrency: usize,
    on_done: impl Fn(&Path, anyhow::Result<GitOutput>) + Sync,
) {
    run_many(repos, concurrency, fetch, on_done);
}

/// `fetch_many` 의 본체. 작업을 주입할 수 있게 분리 (동시 실행 수 테스트용).
#[cfg_attr(not(test), allow(dead_code))]
fn run_many<T>(
    repos: &[PathBuf],
    concurrency: usize,
    work: impl Fn(&Path) -> T + Sync,
    on_done: impl Fn(&Path, T) + Sync,
) {
    let workers = concurrency.max(1).min(repos.len());
    let next = AtomicUsize::new(0);
    thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(repo) = repos.get(i) else { break };
                let result = work(repo);
                on_done(repo, result);
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::repo::BranchInfo;
    use std::sync::Mutex;
    use tempfile::TempDir;

    /// 테스트용 git 실행 (작성자·기본 브랜치를 고정). 실패하면 패닉.
    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "init.defaultBranch=main",
                "-c",
                "commit.gpgsign=false",
            ])
            .arg("-C")
            .arg(dir)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn commit(dir: &Path, file: &str) {
        std::fs::write(dir.join(file), file).unwrap();
        git(dir, &["add", file]);
        git(dir, &["commit", "-q", "-m", file]);
    }

    /// tmp 안에 bare 원격(`remote.git`, main 에 커밋 1개)과 그 clone(`work`)을 만든다.
    struct Fixture {
        tmp: TempDir,
        remote: PathBuf,
        work: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let tmp = TempDir::new().unwrap();
            let seed = tmp.path().join("seed");
            std::fs::create_dir(&seed).unwrap();
            git(&seed, &["init", "-q", "-b", "main"]);
            commit(&seed, "a.txt");
            let remote = tmp.path().join("remote.git");
            git(tmp.path(), &["clone", "-q", "--bare", "seed", "remote.git"]);
            let work = Self::clone_to(&tmp, "work");
            Fixture { tmp, remote, work }
        }

        fn clone_to(tmp: &TempDir, name: &str) -> PathBuf {
            git(tmp.path(), &["clone", "-q", "remote.git", name]);
            tmp.path().join(name)
        }
    }

    #[test]
    fn push_with_upstream_sends_commit() {
        let f = Fixture::new();
        commit(&f.work, "b.txt");
        let head = git(&f.work, &["rev-parse", "HEAD"]);

        let out = push(&f.work, "main", true).unwrap();
        assert!(out.success, "{out:?}");
        assert_eq!(git(&f.remote, &["rev-parse", "main"]), head);
    }

    #[test]
    fn push_without_upstream_sets_upstream() {
        let f = Fixture::new();
        git(&f.work, &["switch", "-q", "-c", "feature"]);
        commit(&f.work, "c.txt");

        let out = push(&f.work, "feature", false).unwrap();
        assert!(out.success, "{out:?}");
        assert_eq!(
            git(
                &f.work,
                &["rev-parse", "--abbrev-ref", "feature@{upstream}"]
            ),
            "origin/feature"
        );
        assert_eq!(
            git(&f.remote, &["rev-parse", "feature"]),
            git(&f.work, &["rev-parse", "HEAD"])
        );
    }

    #[test]
    fn fetch_brings_new_remote_commits() {
        let f = Fixture::new();
        let other = Fixture::clone_to(&f.tmp, "other");
        commit(&other, "d.txt");
        commit(&other, "e.txt");
        git(&other, &["push", "-q"]);

        let out = fetch(&f.work).unwrap();
        assert!(out.success, "{out:?}");
        assert_eq!(
            git(&f.work, &["rev-list", "--count", "main..origin/main"]),
            "2"
        );
    }

    #[test]
    fn pull_fast_forwards() {
        let f = Fixture::new();
        let other = Fixture::clone_to(&f.tmp, "other");
        commit(&other, "d.txt");
        git(&other, &["push", "-q"]);

        let out = pull(&f.work).unwrap();
        assert!(out.success, "{out:?}");
        assert_eq!(
            git(&f.work, &["rev-parse", "HEAD"]),
            git(&other, &["rev-parse", "HEAD"])
        );
        assert!(f.work.join("d.txt").exists());
    }

    #[test]
    fn pull_never_merges_or_rebases_diverged_branch() {
        let f = Fixture::new();
        let other = Fixture::clone_to(&f.tmp, "other");
        commit(&other, "d.txt");
        git(&other, &["push", "-q"]);
        commit(&f.work, "local.txt");
        // 사용자가 pull.rebase=true 를 써도 rebase 하지 않는다
        git(&f.work, &["config", "pull.rebase", "true"]);
        let before = git(&f.work, &["rev-parse", "HEAD"]);

        let out = pull(&f.work).unwrap();
        assert!(!out.success, "{out:?}");
        assert!(
            out.error_line().to_lowercase().contains("fast-forward"),
            "{}",
            out.error_line()
        );
        assert_eq!(git(&f.work, &["rev-parse", "HEAD"]), before);
    }

    #[test]
    fn fetch_from_missing_remote_fails_with_message() {
        let f = Fixture::new();
        std::fs::remove_dir_all(&f.remote).unwrap();

        let out = fetch(&f.work).unwrap();
        assert!(!out.success);
        assert!(!out.timed_out);
        let line = out.error_line();
        assert!(!line.is_empty());
        assert!(!line.starts_with("fatal: "), "{line}");
        assert!(
            line.contains("remote.git") || line.contains("repository"),
            "{line}"
        );
    }

    #[test]
    fn run_git_in_missing_dir_is_failed_output_not_err() {
        let tmp = TempDir::new().unwrap();
        let out = run_git(&tmp.path().join("nope"), &["status"], GIT_TIMEOUT).unwrap();
        assert!(!out.success);
        assert_eq!(out.code, Some(128));
    }

    #[test]
    fn slow_command_times_out_and_is_killed() {
        let tmp = TempDir::new().unwrap();
        let started = Instant::now();
        let out = run_git(
            tmp.path(),
            &["-c", "alias.slow=!sleep 5", "slow"],
            Duration::from_millis(300),
        )
        .unwrap();
        assert!(out.timed_out);
        assert!(!out.success);
        assert_eq!(out.error_line(), "timed out after 60s");
        // 손자 프로세스(sleep)까지 죽여서 5초를 기다리지 않는다.
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn large_output_does_not_block() {
        let tmp = TempDir::new().unwrap();
        // 파이프 버퍼(64KB)보다 큰 출력.
        let out = run_git(
            tmp.path(),
            &["-c", "alias.big=!yes x | head -c 300000", "big"],
            Duration::from_secs(10),
        )
        .unwrap();
        assert!(out.success, "{out:?}");
        assert_eq!(out.stdout.len(), 300000);
    }

    #[test]
    fn delete_branch_only_merged() {
        let f = Fixture::new();
        git(&f.work, &["branch", "merged"]);
        git(&f.work, &["switch", "-q", "-c", "unmerged"]);
        commit(&f.work, "f.txt");
        git(&f.work, &["switch", "-q", "main"]);

        let ok = delete_branch(&f.work, "merged").unwrap();
        assert!(ok.success, "{ok:?}");

        let refused = delete_branch(&f.work, "unmerged").unwrap();
        assert!(!refused.success);
        assert!(
            refused.error_line().contains("not fully merged"),
            "{refused:?}"
        );

        let branches = git(&f.work, &["branch", "--format=%(refname:short)"]);
        assert!(!branches.lines().any(|b| b == "merged"));
        assert!(branches.lines().any(|b| b == "unmerged"));
    }

    #[test]
    fn deletable_branches_rule() {
        let b = |name: &str, merged: bool, is_head: bool| BranchInfo {
            name: name.into(),
            upstream: None,
            ahead: 0,
            behind: 0,
            merged,
            is_head,
        };
        let info = RepoInfo {
            branch: "dev".into(),
            branches: vec![
                b("dev", true, true),
                b("main", true, false),
                b("master", true, false),
                b("feature/done", true, false),
                b("wip", false, false),
                b("old", true, false),
            ],
            ..Default::default()
        };
        assert_eq!(deletable_branches(&info), vec!["feature/done", "old"]);
    }

    #[test]
    fn error_line_formats() {
        let out = |stderr: &str, code| GitOutput {
            success: false,
            timed_out: false,
            code,
            stdout: String::new(),
            stderr: stderr.into(),
        };
        assert_eq!(
            out("\n  fatal: bad thing\nmore\n", Some(128)).error_line(),
            "bad thing"
        );
        assert_eq!(out("error: nope", Some(1)).error_line(), "nope");
        assert_eq!(
            out("To origin\n ! [rejected]", Some(1)).error_line(),
            "To origin"
        );
        assert_eq!(out("", Some(3)).error_line(), "git exited with 3");
    }

    #[test]
    fn run_many_respects_concurrency() {
        let repos: Vec<PathBuf> = (0..12).map(|i| PathBuf::from(format!("r{i}"))).collect();
        let running = AtomicUsize::new(0);
        let max_seen = AtomicUsize::new(0);
        let done = Mutex::new(Vec::new());

        run_many(
            &repos,
            3,
            |_| {
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                max_seen.fetch_max(now, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(30));
                running.fetch_sub(1, Ordering::SeqCst);
            },
            |p, ()| done.lock().unwrap().push(p.to_path_buf()),
        );

        assert_eq!(max_seen.load(Ordering::SeqCst), 3);
        let mut done = done.into_inner().unwrap();
        done.sort();
        let mut expected = repos.clone();
        expected.sort();
        assert_eq!(done, expected);
    }

    #[test]
    fn fetch_many_reports_every_repo() {
        let f = Fixture::new();
        let second = Fixture::clone_to(&f.tmp, "second");
        let broken = f.tmp.path().join("not-a-repo");
        std::fs::create_dir(&broken).unwrap();
        let repos = vec![f.work.clone(), second.clone(), broken.clone()];

        let results = Mutex::new(Vec::new());
        fetch_many(&repos, 2, |p, r| {
            results
                .lock()
                .unwrap()
                .push((p.to_path_buf(), r.unwrap().success));
        });

        let mut results = results.into_inner().unwrap();
        results.sort();
        let mut expected = vec![(f.work, true), (second, true), (broken, false)];
        expected.sort();
        assert_eq!(results, expected);
    }
}
