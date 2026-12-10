//! 스캔 통합 테스트: tempfile 임시 저장소만 쓴다. 저장소 준비는 git CLI 로.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use super::{
    discover,
    repo::collect,
    scan_all,
    status::{status, Status},
    DiscoverOptions,
};

/// 사용자의 전역 git 설정(서명, hook, 기본 브랜치 등)에 영향받지 않게 실행한다.
fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .expect("git not found");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn init(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
}

fn commit_file(dir: &Path, file: &str, content: &str, msg: &str) {
    fs::write(dir.join(file), content).unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-q", "-m", msg]);
}

/// 커밋 하나 있는 저장소
fn repo_with_commit(dir: &Path) {
    init(dir);
    commit_file(dir, "a.txt", "one\n", "first");
}

/// bare 원격 + push 된 클론 하나. (원격 경로, 클론 경로)
fn with_remote(tmp: &Path) -> (PathBuf, PathBuf) {
    let remote = tmp.join("remote.git");
    fs::create_dir_all(&remote).unwrap();
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    let a = tmp.join("a");
    repo_with_commit(&a);
    git(&a, &["remote", "add", "origin", remote.to_str().unwrap()]);
    git(&a, &["push", "-q", "-u", "origin", "main"]);
    (remote, a)
}

// --- collect -----------------------------------------------------------------

#[test]
fn clean_repo_without_remote() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("clean");
    repo_with_commit(&dir);

    let r = collect(&dir);
    assert_eq!(r.error, None);
    assert_eq!(r.name, "clean");
    assert_eq!(r.branch, "main");
    assert!(!r.detached);
    assert!(!r.has_remote);
    assert_eq!(r.upstream, None);
    assert_eq!((r.modified, r.untracked, r.conflicted), (0, 0, 0));
    assert!(r.unpushed_commits.is_empty(), "no remote → nothing to push");
    let last = r.last_commit.as_ref().unwrap();
    assert_eq!(last.summary, "first");
    assert_eq!(last.id.len(), 7);
    assert_eq!(last.files_changed, 1);
    assert_eq!(r.last_activity, Some(last.time));
    assert_eq!(r.branches.len(), 1);
    assert!(r.branches[0].is_head && r.branches[0].merged);
    assert_eq!(status(&r, false), Status::Clean);
}

#[test]
fn modified_and_staged_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    repo_with_commit(&dir);
    commit_file(&dir, "b.txt", "b\n", "second");
    // a: 작업 트리만 수정, b: stage 후 다시 수정 (같은 파일은 한 번만 센다), c: 새 파일 stage
    fs::write(dir.join("a.txt"), "changed\n").unwrap();
    fs::write(dir.join("b.txt"), "b2\n").unwrap();
    git(&dir, &["add", "b.txt"]);
    fs::write(dir.join("b.txt"), "b3\n").unwrap();
    fs::write(dir.join("c.txt"), "c\n").unwrap();
    git(&dir, &["add", "c.txt"]);

    let r = collect(&dir);
    assert_eq!(r.error, None);
    assert_eq!(r.modified, 3);
    assert_eq!(r.untracked, 0);
    let codes = |v: &[super::repo::FileChange]| {
        v.iter()
            .map(|f| format!("{} {}", f.code, f.path))
            .collect::<Vec<_>>()
    };
    assert_eq!(codes(&r.staged), vec!["M b.txt", "A c.txt"]);
    assert_eq!(codes(&r.unstaged), vec!["M a.txt", "M b.txt"]);
    assert!(r.last_activity.unwrap() >= r.last_commit.as_ref().unwrap().time);
    assert_eq!(status(&r, false), Status::Dirty);
}

#[test]
fn untracked_files_respect_gitignore() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    repo_with_commit(&dir);
    commit_file(&dir, ".gitignore", "*.log\n", "ignore logs");
    fs::write(dir.join("new.txt"), "x").unwrap();
    fs::write(dir.join("debug.log"), "x").unwrap();

    let r = collect(&dir);
    assert_eq!(r.modified, 0);
    assert_eq!(r.untracked, 1);
    assert_eq!(r.unstaged[0].code, "??");
    assert_eq!(r.unstaged[0].path, "new.txt");
    assert_eq!(status(&r, false), Status::Dirty);
}

#[test]
fn ahead_and_behind_against_bare_remote() {
    let tmp = tempfile::tempdir().unwrap();
    let (remote, a) = with_remote(tmp.path());

    let r = collect(&a);
    assert!(r.has_remote);
    assert_eq!(r.upstream.as_deref(), Some("origin/main"));
    assert_eq!((r.ahead, r.behind), (0, 0));
    assert!(r.unpushed_commits.is_empty());
    assert_eq!(status(&r, false), Status::Clean);

    // 다른 클론에서 push → a 는 fetch 후 behind 1
    let b = tmp.path().join("b");
    git(
        tmp.path(),
        &["clone", "-q", remote.to_str().unwrap(), b.to_str().unwrap()],
    );
    commit_file(&b, "b.txt", "b\n", "from b");
    git(&b, &["push", "-q"]);
    git(&a, &["fetch", "-q"]);
    let r = collect(&a);
    assert_eq!((r.ahead, r.behind), (0, 1));
    assert_eq!(status(&r, false), Status::Behind);

    // 로컬 커밋 두 개 → ahead 2, behind 1
    commit_file(&a, "c.txt", "c\n", "local 1");
    commit_file(&a, "d.txt", "d\n", "local 2");
    let r = collect(&a);
    assert_eq!((r.ahead, r.behind), (2, 1));
    let summaries: Vec<_> = r.unpushed_commits.iter().map(|c| &c.summary).collect();
    assert_eq!(summaries, vec!["local 2", "local 1"], "newest first");
    assert_eq!(r.branches[0].ahead, 2);
    assert_eq!(r.branches[0].behind, 1);
    assert_eq!(status(&r, false), Status::Unpushed);
}

#[test]
fn branch_without_upstream() {
    let tmp = tempfile::tempdir().unwrap();
    let (_remote, a) = with_remote(tmp.path());
    git(&a, &["switch", "-q", "-c", "feat"]);
    commit_file(&a, "f.txt", "f\n", "feature work");

    let r = collect(&a);
    assert_eq!(r.branch, "feat");
    assert_eq!(r.upstream, None);
    assert!(r.has_remote);
    assert_eq!((r.ahead, r.behind), (0, 0));
    // upstream 이 없으면 어느 원격 브랜치에도 없는 커밋을 보여준다
    assert_eq!(r.unpushed_commits.len(), 1);
    assert_eq!(r.unpushed_commits[0].summary, "feature work");
    assert_eq!(status(&r, false), Status::Unpushed);

    let feat = r.branches.iter().find(|b| b.name == "feat").unwrap();
    let main = r.branches.iter().find(|b| b.name == "main").unwrap();
    assert!(feat.is_head && feat.upstream.is_none());
    assert_eq!(main.upstream.as_deref(), Some("origin/main"));
    assert!(main.merged, "main is an ancestor of feat");
    assert!(!main.is_head);
}

#[test]
fn unmerged_branch_is_not_merged() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    repo_with_commit(&dir);
    git(&dir, &["switch", "-q", "-c", "side"]);
    commit_file(&dir, "s.txt", "s\n", "side");
    git(&dir, &["switch", "-q", "main"]);

    let r = collect(&dir);
    let side = r.branches.iter().find(|b| b.name == "side").unwrap();
    assert!(!side.merged);
}

#[test]
fn stash_count() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    repo_with_commit(&dir);
    fs::write(dir.join("a.txt"), "wip\n").unwrap();
    git(&dir, &["stash", "-q"]);
    fs::write(dir.join("a.txt"), "wip2\n").unwrap();
    git(&dir, &["stash", "-q"]);

    let r = collect(&dir);
    assert_eq!(r.stash_count, 2);
    assert_eq!(r.modified, 0);
    assert_eq!(status(&r, false), Status::Clean);
}

#[test]
fn detached_head() {
    let tmp = tempfile::tempdir().unwrap();
    let (_remote, a) = with_remote(tmp.path());
    commit_file(&a, "b.txt", "b\n", "second");
    git(&a, &["checkout", "-q", "--detach", "HEAD~1"]);

    let r = collect(&a);
    assert!(r.detached);
    assert!(r.branch.starts_with("(detached ") && r.branch.len() == "(detached )".len() + 7);
    assert_eq!(r.upstream, None);
    assert!(r.unpushed_commits.is_empty());
    assert_eq!(status(&r, false), Status::Clean);
}

#[test]
fn empty_repo_without_commits() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("empty");
    init(&dir);
    fs::write(dir.join("x.txt"), "x").unwrap();

    let r = collect(&dir);
    assert_eq!(r.error, None);
    assert_eq!(r.branch, "main");
    assert_eq!(r.last_commit, None);
    assert_eq!(r.untracked, 1);
    assert!(r.last_activity.is_some(), "falls back to file mtime");
}

#[test]
fn merge_conflict() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    repo_with_commit(&dir);
    git(&dir, &["switch", "-q", "-c", "other"]);
    commit_file(&dir, "a.txt", "other\n", "other");
    git(&dir, &["switch", "-q", "main"]);
    commit_file(&dir, "a.txt", "mine\n", "mine");
    // 충돌로 실패하는 게 정상이라 git() 헬퍼 대신 직접 실행
    let out = Command::new("git")
        .args(["merge", "-q", "other"])
        .current_dir(&dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(!out.status.success());

    let r = collect(&dir);
    assert_eq!(r.conflicted, 1);
    assert_eq!(status(&r, false), Status::Conflict);
}

#[test]
fn bare_repo_is_readable() {
    let tmp = tempfile::tempdir().unwrap();
    let (remote, _a) = with_remote(tmp.path());

    let r = collect(&remote);
    assert_eq!(r.error, None);
    assert_eq!(r.name, "remote.git");
    assert_eq!(r.branch, "main");
    assert!(r.last_commit.is_some());
}

#[test]
fn broken_repo_reports_error() {
    let tmp = tempfile::tempdir().unwrap();
    // .git 이 아무것도 아닌 곳을 가리키는 파일
    let broken = tmp.path().join("broken");
    fs::create_dir_all(&broken).unwrap();
    fs::write(broken.join(".git"), "gitdir: /nonexistent/path\n").unwrap();
    // 빈 .git 폴더
    let empty = tmp.path().join("empty-dotgit");
    fs::create_dir_all(empty.join(".git")).unwrap();

    for dir in [&broken, &empty] {
        let r = collect(dir);
        assert!(r.error.is_some(), "{} should fail", dir.display());
        assert_eq!(status(&r, false), Status::Error);
    }
}

// --- discover / scan_all ----------------------------------------------------

fn opts(max_depth: usize) -> DiscoverOptions {
    DiscoverOptions {
        max_depth,
        ignore: Vec::new(),
    }
}

fn names(root: &Path, paths: &[PathBuf]) -> Vec<String> {
    let root = root.canonicalize().unwrap();
    paths
        .iter()
        .map(|p| p.strip_prefix(&root).unwrap().display().to_string())
        .collect()
}

#[test]
fn discover_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    repo_with_commit(&root.join("top"));
    // 저장소 안의 저장소는 찾지 않는다
    repo_with_commit(&root.join("top/vendor/inner"));
    repo_with_commit(&root.join("group/one"));
    repo_with_commit(&root.join("group/sub/two")); // 깊이 3
    repo_with_commit(&root.join("a/b/c/deep")); // 깊이 4
    repo_with_commit(&root.join("node_modules/pkg"));
    repo_with_commit(&root.join("x/target/r"));
    repo_with_commit(&root.join("old/archive/r"));
    // bare 저장소와 worktree
    git(root, &["init", "-q", "--bare", "-b", "main", "server.git"]);
    git(
        &root.join("top"),
        &["worktree", "add", "-q", "../top-wt", "-b", "wt"],
    );

    let found = discover(&[root.to_path_buf()], &opts(3)).unwrap();
    assert_eq!(
        names(root, &found),
        vec![
            "group/one",
            "group/sub/two",
            "old/archive/r",
            "server.git",
            "top",
        ]
    );

    let found = discover(&[root.to_path_buf()], &opts(4)).unwrap();
    assert!(names(root, &found).contains(&"a/b/c/deep".to_string()));

    let found = discover(&[root.to_path_buf()], &opts(2)).unwrap();
    assert!(!names(root, &found).contains(&"group/sub/two".to_string()));

    let o = DiscoverOptions {
        max_depth: 3,
        ignore: vec!["**/archive/**".into()],
    };
    let found = discover(&[root.to_path_buf()], &o).unwrap();
    assert!(!names(root, &found).contains(&"old/archive/r".to_string()));

    // worktree 는 원 저장소 행에 묶인다 (SPEC 2장)
    let top = collect(&root.join("top"));
    assert_eq!(top.worktrees.len(), 1);
    assert_eq!(top.worktrees[0].branch, "wt");
    // worktree 자체를 열어도 읽히고, 그쪽엔 worktree 목록이 없다
    let wt = collect(&root.join("top-wt"));
    assert_eq!(wt.error, None);
    assert_eq!(wt.branch, "wt");
    assert!(wt.worktrees.is_empty());
}

#[test]
fn worktrees_are_collected_on_main_repo() {
    let tmp = tempfile::tempdir().unwrap();
    let (_remote, clone) = with_remote(tmp.path());
    // 원 저장소 안 (.claude/worktrees/…) 과 옆 폴더에 하나씩
    git(
        &clone,
        &[
            "worktree",
            "add",
            "-q",
            ".claude/worktrees/inside",
            "-b",
            "inside",
        ],
    );
    let side = tmp.path().join("side");
    git(
        &clone,
        &[
            "worktree",
            "add",
            "-q",
            side.to_str().unwrap(),
            "-b",
            "side",
        ],
    );
    let gone = tmp.path().join("gone");
    git(
        &clone,
        &[
            "worktree",
            "add",
            "-q",
            gone.to_str().unwrap(),
            "-b",
            "gone",
        ],
    );
    git(&clone, &["worktree", "lock", gone.to_str().unwrap()]);
    fs::remove_dir_all(&gone).unwrap();

    // side: 커밋 하나 + 수정 + untracked, upstream 을 main 으로
    commit_file(&side, "s.txt", "s\n", "side work");
    git(&side, &["branch", "-q", "--set-upstream-to", "origin/main"]);
    fs::write(side.join("a.txt"), "changed\n").unwrap();
    fs::write(side.join("new.txt"), "n\n").unwrap();

    let r = collect(&clone);
    assert_eq!(r.error, None);
    // 원 저장소는 .claude 폴더가 untracked 로 보일 뿐, worktree 변경이 섞이지 않는다
    assert_eq!(r.modified, 0);
    let by = |b: &str| r.worktrees.iter().find(|w| w.branch == b).cloned();
    assert_eq!(r.worktrees.len(), 3, "{:?}", r.worktrees);

    let inside = by("inside").expect("inside worktree");
    assert!(!inside.missing && !inside.is_dirty() && !inside.needs_attention());

    let s = by("side").expect("side worktree");
    assert_eq!((s.modified, s.untracked, s.ahead), (1, 1, 1));
    assert_eq!(s.upstream.as_deref(), Some("origin/main"));
    assert!(s.needs_attention());

    let g = r
        .worktrees
        .iter()
        .find(|w| w.missing)
        .expect("missing worktree");
    assert!(g.locked);
    assert_eq!(g.name, "gone");
    assert_eq!(g.branch, "gone");
    assert!(g.needs_attention());
}

#[test]
fn worktree_rows_fold_only_when_main_is_scanned() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a");
    let b = tmp.path().join("b");
    repo_with_commit(&a.join("main"));
    fs::create_dir_all(&b).unwrap();
    let wt = b.join("wt");
    git(
        &a.join("main"),
        &["worktree", "add", "-q", wt.to_str().unwrap(), "-b", "wt"],
    );
    // 둘 다 스캔하면 worktree 행은 빠진다
    let both = discover(&[a.clone(), b.clone()], &opts(3)).unwrap();
    assert_eq!(both, vec![a.join("main").canonicalize().unwrap()]);
    // 원 저장소가 스캔 밖이면 worktree 가 행으로 남는다
    let only_b = discover(std::slice::from_ref(&b), &opts(3)).unwrap();
    assert_eq!(only_b, vec![wt.canonicalize().unwrap()]);
}

#[test]
fn submodule_is_not_folded() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = tmp.path().join("lib");
    repo_with_commit(&lib);
    let app = tmp.path().join("app");
    repo_with_commit(&app);
    git(
        &app,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "-q",
            lib.to_str().unwrap(),
            "deps/lib",
        ],
    );
    let sub = app.join("deps/lib");
    assert!(sub.join(".git").is_file());
    assert_eq!(super::linked_worktree_main(&sub), None);
    // 원 저장소 쪽에서도 submodule 은 worktree 로 세지 않는다
    assert!(collect(&app).worktrees.is_empty());
}

#[test]
fn gitglance_ignore_file() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    repo_with_commit(&root.join("keep"));
    repo_with_commit(&root.join("old")); // 저장소 자체를 제외
    repo_with_commit(&root.join("vendor/a/r")); // 폴더째 제외
    repo_with_commit(&root.join("tmp-1")); // glob
    repo_with_commit(&root.join("group/x"));
    repo_with_commit(&root.join("group/y")); // 하위 폴더의 ignore 파일
    repo_with_commit(&root.join("deep/z/old")); // `old` 는 루트 기준이라 여기는 안 걸림
    fs::write(
        root.join(super::IGNORE_FILE),
        "# comment\n\n/old\nvendor/\ntmp-*\n[bad\n",
    )
    .unwrap();
    fs::write(root.join("group").join(super::IGNORE_FILE), "y\n").unwrap();

    let found = discover(&[root.to_path_buf()], &opts(3)).unwrap();
    assert_eq!(names(root, &found), vec!["deep/z/old", "group/x", "keep"]);
}

#[test]
fn root_that_is_a_repo_and_duplicates() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    repo_with_commit(&dir);
    let found = discover(&[dir.clone(), dir.clone()], &opts(3)).unwrap();
    assert_eq!(found, vec![dir.canonicalize().unwrap()]);
}

#[test]
fn missing_root_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(discover(&[tmp.path().join("nope")], &opts(3)).is_err());
    let file = tmp.path().join("f");
    fs::write(&file, "").unwrap();
    assert!(discover(&[file], &opts(3)).is_err());
}

#[test]
fn scan_all_keeps_order_and_isolates_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for i in 0..6 {
        repo_with_commit(&root.join(format!("r{i}")));
    }
    let broken = root.join("r3x");
    fs::create_dir_all(broken.join(".git")).unwrap();

    let paths = discover(&[root.to_path_buf()], &opts(1)).unwrap();
    let repos = scan_all(&paths);
    let got: Vec<_> = repos.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(got, vec!["r0", "r1", "r2", "r3", "r3x", "r4", "r5"]);
    for r in &repos {
        assert_eq!(r.error.is_some(), r.name == "r3x", "{}", r.name);
    }
    assert!(scan_all(&[]).is_empty());
}
