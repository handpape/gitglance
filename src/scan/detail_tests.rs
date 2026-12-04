//! detail.rs 테스트: tempfile 임시 저장소만 쓴다. 저장소 준비는 git CLI 로.

use std::{fs, path::Path, process::Command};

use chrono::{Local, TimeZone};

use super::*;
use crate::scan::repo::{collect, FileChange};

/// 사용자의 전역 git 설정에 영향받지 않게 실행한다.
fn git_env(dir: &Path, args: &[&str], envs: &[(&str, String)]) -> String {
    let mut cmd = Command::new("git");
    cmd.args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .env("GIT_TERMINAL_PROMPT", "0");
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("git not found");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn git(dir: &Path, args: &[&str]) -> String {
    git_env(dir, args, &[])
}

fn init(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
}

fn commit_all(dir: &Path, msg: &str) {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", msg]);
}

/// 지정 시각의 빈 커밋
fn commit_at(dir: &Path, msg: &str, t: i64) {
    let date = format!("@{t} +0000");
    git_env(
        dir,
        &["commit", "-q", "--allow-empty", "-m", msg],
        &[
            ("GIT_AUTHOR_DATE", date.clone()),
            ("GIT_COMMITTER_DATE", date),
        ],
    );
}

fn status(dir: &Path) -> String {
    git(dir, &["status", "--porcelain", "--untracked-files=all"])
}

fn find<'a>(list: &'a [FileChange], path: &str) -> &'a FileChange {
    list.iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("{path} not in {list:?}"))
}

fn counts(f: &FileChange) -> (Option<usize>, Option<usize>) {
    (f.additions, f.deletions)
}

/// 오늘 로컬 정오 (자정 근처·서머타임 경계를 피하려고)
fn local_noon() -> i64 {
    let today = Local::now().date_naive();
    Local
        .from_local_datetime(&today.and_hms_opt(12, 0, 0).unwrap())
        .earliest()
        .unwrap()
        .timestamp()
}

const BASE: &str = "l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10\n";

/// a.txt(10줄), gone.txt(3줄), bin.dat 이 커밋된 저장소
fn sample(dir: &Path) {
    init(dir);
    fs::write(dir.join("a.txt"), BASE).unwrap();
    fs::write(dir.join("gone.txt"), "x\ny\nz\n").unwrap();
    fs::write(dir.join("bin.dat"), [0u8, 1, 2, 3, 0, 255]).unwrap();
    commit_all(dir, "init");
}

// --- fill_detail: 줄 수 -------------------------------------------------------

#[test]
fn line_counts_for_each_kind() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    sample(&dir);

    // unstaged 수정: l2 바꾸고 줄 하나 추가 → +2 -1
    fs::write(
        dir.join("a.txt"),
        BASE.replace("l2\n", "L2\n").replace("l10\n", "l10\nl11\n"),
    )
    .unwrap();
    // unstaged 삭제 → -3
    fs::remove_file(dir.join("gone.txt")).unwrap();
    // staged 새 파일 → +2
    fs::write(dir.join("new.txt"), "n1\nn2\n").unwrap();
    git(&dir, &["add", "new.txt"]);
    // untracked: 끝 개행 없는 3줄
    fs::write(dir.join("u.txt"), "u1\nu2\nu3").unwrap();
    // untracked 폴더 (2 + 1 줄, 바이너리 하나는 제외)
    fs::create_dir_all(dir.join("ud/sub")).unwrap();
    fs::write(dir.join("ud/x.txt"), "1\n2\n").unwrap();
    fs::write(dir.join("ud/sub/y.txt"), "3\n").unwrap();
    fs::write(dir.join("ud/z.bin"), [0u8, 0, 1]).unwrap();
    // 바이너리 수정
    fs::write(dir.join("bin.dat"), [9u8, 0, 9]).unwrap();

    let mut info = collect(&dir);
    assert_eq!(info.error, None);
    fill_detail(&mut info, local_noon()).unwrap();

    assert_eq!(counts(find(&info.unstaged, "a.txt")), (Some(2), Some(1)));
    assert_eq!(counts(find(&info.unstaged, "gone.txt")), (Some(0), Some(3)));
    assert_eq!(counts(find(&info.staged, "new.txt")), (Some(2), Some(0)));
    assert_eq!(counts(find(&info.unstaged, "u.txt")), (Some(3), Some(0)));
    assert_eq!(counts(find(&info.unstaged, "ud/")), (Some(3), Some(0)));
    assert_eq!(counts(find(&info.unstaged, "bin.dat")), (None, None));
}

#[test]
fn staged_and_unstaged_counts_of_same_file() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    sample(&dir);
    fs::write(dir.join("a.txt"), BASE.replace("l1\n", "L1\n")).unwrap();
    git(&dir, &["add", "a.txt"]);
    fs::write(dir.join("a.txt"), BASE.replace("l1\n", "L1\n") + "extra\n").unwrap();
    // staged 삭제
    git(&dir, &["rm", "-q", "gone.txt"]);

    let mut info = collect(&dir);
    fill_detail(&mut info, local_noon()).unwrap();
    assert_eq!(counts(find(&info.staged, "a.txt")), (Some(1), Some(1)));
    assert_eq!(counts(find(&info.unstaged, "a.txt")), (Some(1), Some(0)));
    assert_eq!(counts(find(&info.staged, "gone.txt")), (Some(0), Some(3)));
}

#[test]
fn counts_in_repo_without_commits() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    init(&dir);
    fs::write(dir.join("s.txt"), "1\n2\n").unwrap();
    git(&dir, &["add", "s.txt"]);
    fs::write(dir.join("u.txt"), "1\n").unwrap();

    let mut info = collect(&dir);
    fill_detail(&mut info, local_noon()).unwrap();
    assert_eq!(counts(find(&info.staged, "s.txt")), (Some(2), Some(0)));
    assert_eq!(counts(find(&info.unstaged, "u.txt")), (Some(1), Some(0)));
    assert_eq!(info.activity_14d, Some(vec![0; 14]));
}

// --- file_diff ----------------------------------------------------------------

fn line(kind: DiffLineKind, old: Option<u32>, new: Option<u32>, text: &str) -> DiffLine {
    DiffLine {
        kind,
        old_no: old,
        new_no: new,
        text: text.into(),
    }
}

#[test]
fn unstaged_diff_lines_and_numbers() {
    use DiffLineKind::*;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    sample(&dir);
    fs::write(dir.join("a.txt"), BASE.replace("l5\n", "five\n")).unwrap();

    let d = file_diff(&dir, "a.txt", false).unwrap();
    assert_eq!(
        d,
        vec![
            line(Hunk, None, None, "@@ -2,7 +2,7 @@ l1"),
            line(Context, Some(2), Some(2), "l2"),
            line(Context, Some(3), Some(3), "l3"),
            line(Context, Some(4), Some(4), "l4"),
            line(Del, Some(5), None, "l5"),
            line(Add, None, Some(5), "five"),
            line(Context, Some(6), Some(6), "l6"),
            line(Context, Some(7), Some(7), "l7"),
            line(Context, Some(8), Some(8), "l8"),
        ]
    );
    // staged 쪽은 변경 없음
    assert!(file_diff(&dir, "a.txt", true).unwrap().is_empty());
}

#[test]
fn staged_diff_differs_from_unstaged() {
    use DiffLineKind::*;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    sample(&dir);
    // index: 맨 앞에 줄 추가, workdir: 거기에 맨 끝 줄 삭제까지
    fs::write(dir.join("a.txt"), format!("top\n{BASE}")).unwrap();
    git(&dir, &["add", "a.txt"]);
    fs::write(
        dir.join("a.txt"),
        format!("top\n{}", BASE.replace("l10\n", "")),
    )
    .unwrap();

    let staged = file_diff(&dir, "a.txt", true).unwrap();
    assert_eq!(
        staged,
        vec![
            line(Hunk, None, None, "@@ -1,3 +1,4 @@"),
            line(Add, None, Some(1), "top"),
            line(Context, Some(1), Some(2), "l1"),
            line(Context, Some(2), Some(3), "l2"),
            line(Context, Some(3), Some(4), "l3"),
        ]
    );

    let unstaged = file_diff(&dir, "a.txt", false).unwrap();
    assert_eq!(unstaged[0], line(Hunk, None, None, "@@ -8,4 +8,3 @@ l6"));
    assert_eq!(unstaged.last().unwrap(), &line(Del, Some(11), None, "l10"));
    assert_eq!(unstaged.iter().filter(|l| l.kind == Del).count(), 1);
    assert_eq!(unstaged.iter().filter(|l| l.kind == Add).count(), 0);
}

#[test]
fn untracked_diff_is_all_add() {
    use DiffLineKind::*;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    sample(&dir);
    fs::write(dir.join("u.txt"), "a\nb\n").unwrap();

    let d = file_diff(&dir, "u.txt", false).unwrap();
    assert_eq!(
        d,
        vec![
            line(Hunk, None, None, "@@ -0,0 +1,2 @@"),
            line(Add, None, Some(1), "a"),
            line(Add, None, Some(2), "b"),
        ]
    );
}

#[test]
fn untracked_dir_diff_lists_each_file() {
    use DiffLineKind::*;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    sample(&dir);
    fs::create_dir_all(dir.join("ud")).unwrap();
    fs::write(dir.join("ud/a.txt"), "1\n").unwrap();
    fs::write(dir.join("ud/b.txt"), "2\n").unwrap();

    let d = file_diff(&dir, "ud/", false).unwrap();
    let metas: Vec<_> = d
        .iter()
        .filter(|l| l.kind == Meta)
        .map(|l| &l.text)
        .collect();
    assert_eq!(metas, ["ud/a.txt", "ud/b.txt"]);
    assert_eq!(d.iter().filter(|l| l.kind == Add).count(), 2);
}

#[test]
fn no_newline_at_end_is_meta() {
    use DiffLineKind::*;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    init(&dir);
    fs::write(dir.join("f.txt"), "a\n").unwrap();
    commit_all(&dir, "init");
    fs::write(dir.join("f.txt"), "a\nb").unwrap();

    let d = file_diff(&dir, "f.txt", false).unwrap();
    assert_eq!(d.last().unwrap().kind, Meta);
    assert_eq!(d.last().unwrap().text, "\\ No newline at end of file");
    assert!(d.contains(&line(Add, None, Some(2), "b")));
}

#[test]
fn binary_diff_is_one_meta_line() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    sample(&dir);
    fs::write(dir.join("bin.dat"), [7u8, 0, 7]).unwrap();
    fs::write(dir.join("new.bin"), [0u8, 1]).unwrap();

    let expect = vec![line(DiffLineKind::Meta, None, None, "binary file")];
    assert_eq!(file_diff(&dir, "bin.dat", false).unwrap(), expect);
    assert_eq!(file_diff(&dir, "new.bin", false).unwrap(), expect);
}

#[test]
fn pathspec_is_literal() {
    // glob 문자가 든 이름도 그 파일 하나만
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    sample(&dir);
    fs::write(dir.join("*.txt"), "star\n").unwrap();
    fs::write(dir.join("a.txt"), "changed\n").unwrap();

    let d = file_diff(&dir, "*.txt", false).unwrap();
    assert!(d.iter().all(|l| l.kind != DiffLineKind::Meta));
    assert_eq!(d.iter().filter(|l| l.kind == DiffLineKind::Add).count(), 1);
}

// --- toggle_stage ---------------------------------------------------------------

/// unstaged → staged → unstaged 왕복 후 status 가 원래와 같은지
fn round_trip(dir: &Path, file: &str) {
    let before = status(dir);
    toggle_stage(dir, file, false).unwrap();
    let staged = status(dir);
    assert_ne!(staged, before, "stage did nothing for {file}");
    toggle_stage(dir, file, true).unwrap();
    assert_eq!(status(dir), before, "round trip changed status for {file}");
}

#[test]
fn toggle_round_trip_modified_new_deleted() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    sample(&dir);
    fs::write(dir.join("a.txt"), "changed\n").unwrap();
    fs::remove_file(dir.join("gone.txt")).unwrap();
    fs::write(dir.join("u.txt"), "new\n").unwrap();
    fs::create_dir_all(dir.join("ud")).unwrap();
    fs::write(dir.join("ud/x.txt"), "x\n").unwrap();

    round_trip(&dir, "a.txt");
    round_trip(&dir, "gone.txt");
    round_trip(&dir, "u.txt");
    round_trip(&dir, "ud/");

    // stage 결과가 git 과 같은 모양인지 (각각 한 번씩)
    toggle_stage(&dir, "a.txt", false).unwrap();
    toggle_stage(&dir, "gone.txt", false).unwrap();
    toggle_stage(&dir, "u.txt", false).unwrap();
    let s = status(&dir);
    assert!(s.contains("M  a.txt"), "{s}");
    assert!(s.contains("D  gone.txt"), "{s}");
    assert!(s.contains("A  u.txt"), "{s}");
}

#[test]
fn unstage_keeps_worktree_changes() {
    // staged + unstaged 가 섞인 파일: unstage 하면 index 만 HEAD 로
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    sample(&dir);
    fs::write(dir.join("a.txt"), "staged\n").unwrap();
    git(&dir, &["add", "a.txt"]);
    fs::write(dir.join("a.txt"), "worktree\n").unwrap();
    assert_eq!(status(&dir), "MM a.txt\n");

    toggle_stage(&dir, "a.txt", true).unwrap();
    assert_eq!(status(&dir), " M a.txt\n");
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "worktree\n");
}

#[test]
fn toggle_round_trip_without_commits() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    init(&dir);
    fs::write(dir.join("f.txt"), "1\n").unwrap();
    round_trip(&dir, "f.txt");

    toggle_stage(&dir, "f.txt", false).unwrap();
    assert_eq!(status(&dir), "A  f.txt\n");
}

// --- activity_14d ---------------------------------------------------------------

#[test]
fn activity_counts_unique_commits_across_branches() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    init(&dir);
    let now = local_noon();
    let day = 86_400;

    commit_at(&dir, "old", now - 15 * day); // 창 밖
    commit_at(&dir, "d13", now - 13 * day); // index 0
    commit_at(&dir, "d3", now - 3 * day);
    // 같은 커밋을 가리키는 브랜치 둘 더
    git(&dir, &["branch", "copy1"]);
    git(&dir, &["branch", "copy2"]);
    // feat 에만 있는 커밋
    git(&dir, &["checkout", "-q", "-b", "feat"]);
    commit_at(&dir, "feat-today", now - 60);
    git(&dir, &["checkout", "-q", "main"]);
    commit_at(&dir, "main-today", now - 30);
    commit_at(&dir, "d1", now - day);

    let mut info = collect(&dir);
    fill_detail(&mut info, now).unwrap();
    let a = info.activity_14d.unwrap();
    let mut expect = vec![0u32; 14];
    expect[0] = 1; // 13일 전
    expect[10] = 1; // 3일 전
    expect[12] = 1; // 어제
    expect[13] = 2; // 오늘 (feat + main)
    assert_eq!(a, expect);
}

// ---------------------------------------------------------------------------
// 6단계 데이터: commit, stash, recent_commits
// ---------------------------------------------------------------------------

/// 임시 저장소 로컬 config 에 커밋 작성자를 넣는다 (git2 의 `repo.signature()` 가 읽음).
fn set_local_user(dir: &Path) {
    git(dir, &["config", "user.name", "Local Tester"]);
    git(dir, &["config", "user.email", "local@example.com"]);
}

fn head_full(dir: &Path) -> String {
    git(dir, &["rev-parse", "HEAD"]).trim().to_string()
}

#[test]
fn commit_creates_commit_from_index() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init(dir);
    set_local_user(dir);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(dir, "first");
    let parent = head_full(dir);

    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    fs::write(dir.join("b.txt"), "unstaged\n").unwrap();
    git(dir, &["add", "a.txt"]);

    let id = commit(dir, "  second commit \n").unwrap();
    assert_eq!(id.len(), 7);
    assert!(head_full(dir).starts_with(&id));
    assert_eq!(
        git(dir, &["log", "-1", "--format=%B"]).trim_end(),
        "second commit"
    );
    assert_eq!(git(dir, &["rev-parse", "HEAD^"]).trim(), parent);
    assert_eq!(
        git(dir, &["log", "-1", "--format=%an <%ae>|%cn <%ce>"]).trim(),
        "Local Tester <local@example.com>|Local Tester <local@example.com>"
    );
    // index 는 새 HEAD 와 같고, staged 안 한 파일은 그대로 untracked
    assert_eq!(status(dir), "?? b.txt\n");
    assert_eq!(git(dir, &["show", "HEAD:a.txt"]), "one\ntwo\n");
}

#[test]
fn commit_first_commit_in_empty_repo() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init(dir);
    set_local_user(dir);
    fs::write(dir.join("a.txt"), "hello\n").unwrap();
    git(dir, &["add", "a.txt"]);

    let id = commit(dir, "initial").unwrap();
    assert!(head_full(dir).starts_with(&id));
    assert_eq!(
        git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "main"
    );
    assert_eq!(git(dir, &["rev-list", "--count", "HEAD"]).trim(), "1");
    assert_eq!(status(dir), "");
}

#[test]
fn commit_rejects_empty_message() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init(dir);
    set_local_user(dir);
    fs::write(dir.join("a.txt"), "x\n").unwrap();
    git(dir, &["add", "a.txt"]);
    let err = commit(dir, "  \n\t").unwrap_err();
    assert!(err.to_string().contains("empty"), "{err}");
    assert!(git_env_ok(dir, &["rev-parse", "HEAD"]).is_none());
}

#[test]
fn commit_rejects_nothing_staged() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init(dir);
    set_local_user(dir);
    // 커밋 없는 저장소, index 비어 있음
    fs::write(dir.join("a.txt"), "x\n").unwrap();
    let err = commit(dir, "msg").unwrap_err();
    assert_eq!(err.to_string(), "nothing staged");

    // 커밋 뒤 작업 트리만 바뀜
    commit_all(dir, "first");
    let before = head_full(dir);
    fs::write(dir.join("a.txt"), "y\n").unwrap();
    let err = commit(dir, "msg").unwrap_err();
    assert_eq!(err.to_string(), "nothing staged");
    assert_eq!(head_full(dir), before);
}

#[test]
fn commit_requires_signature() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init(dir);
    // 로컬 config 의 빈 user.* 가 전역 값을 덮어서 signature 를 만들 수 없게 한다
    git(dir, &["config", "user.name", ""]);
    git(dir, &["config", "user.email", ""]);
    fs::write(dir.join("a.txt"), "x\n").unwrap();
    git(dir, &["add", "a.txt"]);
    let err = commit(dir, "msg").unwrap_err();
    assert_eq!(
        err.to_string(),
        "set user.name and user.email in git config"
    );
}

#[test]
fn commit_rejects_conflicts() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init(dir);
    set_local_user(dir);
    fs::write(dir.join("a.txt"), "base\n").unwrap();
    commit_all(dir, "base");
    git(dir, &["checkout", "-q", "-b", "other"]);
    fs::write(dir.join("a.txt"), "other\n").unwrap();
    commit_all(dir, "other");
    git(dir, &["checkout", "-q", "main"]);
    fs::write(dir.join("a.txt"), "main\n").unwrap();
    commit_all(dir, "main");
    // 충돌하는 병합 (실패가 정상이라 결과는 무시)
    let _ = Command::new("git")
        .args(["merge", "-q", "other"])
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output();
    let before = head_full(dir);
    assert!(commit(dir, "msg").is_err());

    // 충돌을 풀어 add 해도 병합 진행 중이면 거부 (부모 하나짜리 커밋이 되면 안 됨)
    fs::write(dir.join("a.txt"), "resolved\n").unwrap();
    git(dir, &["add", "a.txt"]);
    assert!(commit(dir, "msg").is_err());
    assert_eq!(head_full(dir), before);
}

/// 실패해도 되는 git 실행: 성공하면 stdout
fn git_env_ok(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn stash_list_and_diff() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init(dir);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    fs::write(dir.join("b.txt"), "bee\n").unwrap();
    commit_all(dir, "first");

    assert!(stash_list(dir).unwrap().is_empty());
    assert!(stash_diff(dir, 0).is_err());

    fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    git(dir, &["stash", "push", "-q", "-m", "older work"]);
    fs::write(dir.join("b.txt"), "BEE\n").unwrap();
    fs::write(dir.join("a.txt"), "uno\n").unwrap();
    git(dir, &["stash", "push", "-q", "-m", "newer work"]);

    let list = stash_list(dir).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].index, 0);
    assert_eq!(list[1].index, 1);
    assert!(list[0].message.ends_with("newer work"), "{list:?}");
    assert!(list[1].message.ends_with("older work"), "{list:?}");
    assert!(list[0].time > 0);

    // stash@{1}: a.txt 에 한 줄 추가
    let older = stash_diff(dir, 1).unwrap();
    let texts: Vec<(DiffLineKind, &str)> =
        older.iter().map(|l| (l.kind, l.text.as_str())).collect();
    assert_eq!(
        texts,
        vec![
            (DiffLineKind::Meta, "a.txt"),
            (DiffLineKind::Hunk, "@@ -1 +1,2 @@"),
            (DiffLineKind::Context, "one"),
            (DiffLineKind::Add, "two"),
        ]
    );

    // stash@{0}: 파일 두 개, 파일마다 경로 Meta 줄
    let newer = stash_diff(dir, 0).unwrap();
    let metas: Vec<&str> = newer
        .iter()
        .filter(|l| l.kind == DiffLineKind::Meta)
        .map(|l| l.text.as_str())
        .collect();
    assert_eq!(metas, vec!["a.txt", "b.txt"]);
    assert!(newer
        .iter()
        .any(|l| l.kind == DiffLineKind::Del && l.text == "bee"));
    assert!(newer
        .iter()
        .any(|l| l.kind == DiffLineKind::Add && l.text == "uno"));

    assert!(stash_diff(dir, 2).is_err());
}

#[test]
fn recent_commits_order_and_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    init(dir);
    assert!(recent_commits(dir, 10).unwrap().is_empty());

    fs::write(dir.join("a.txt"), "a\n").unwrap();
    fs::write(dir.join("b.txt"), "b\n").unwrap();
    fs::write(dir.join("c.txt"), "c\n").unwrap();
    commit_all(dir, "root");
    fs::write(dir.join("a.txt"), "a2\n").unwrap();
    commit_all(dir, "change a");
    fs::write(dir.join("a.txt"), "a3\n").unwrap();
    fs::remove_file(dir.join("b.txt")).unwrap();
    commit_all(dir, "change a, remove b");

    let all = recent_commits(dir, 10).unwrap();
    let got: Vec<(&str, usize)> = all
        .iter()
        .map(|c| (c.summary.as_str(), c.files_changed))
        .collect();
    assert_eq!(
        got,
        vec![("change a, remove b", 2), ("change a", 1), ("root", 3)]
    );
    assert!(head_full(dir).starts_with(&all[0].id));
    assert_eq!(all[0].id.len(), 7);

    let two = recent_commits(dir, 2).unwrap();
    assert_eq!(two.len(), 2);
    assert_eq!(two[0], all[0]);
    assert_eq!(two[1], all[1]);
}

// ── 7단계: discard ──

/// 테스트용 휴지통: 실제 휴지통 대신 `bin` 폴더로 옮기고 옮긴 이름을 기록
fn fake_trash(bin: &Path) -> impl Fn(&Path) -> Result<()> + '_ {
    move |p: &Path| {
        fs::create_dir_all(bin)?;
        fs::rename(p, bin.join(p.file_name().unwrap()))?;
        Ok(())
    }
}

#[test]
fn discard_modified_keeps_staged_part_and_trashes_current_file() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, bin) = (tmp.path().join("r"), tmp.path().join("bin"));
    init(&dir);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    fs::write(dir.join("keep.txt"), "keep\n").unwrap();
    commit_all(&dir, "init");
    // staged: two, unstaged: three
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    git(&dir, &["add", "a.txt"]);
    fs::write(dir.join("a.txt"), "three\n").unwrap();
    fs::write(dir.join("keep.txt"), "changed\n").unwrap();

    discard(&dir, "a.txt", false, &fake_trash(&bin)).unwrap();

    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "two\n");
    assert_eq!(fs::read_to_string(bin.join("a.txt")).unwrap(), "three\n");
    // 다른 파일은 건드리지 않음
    assert_eq!(
        fs::read_to_string(dir.join("keep.txt")).unwrap(),
        "changed\n"
    );
    assert_eq!(status(&dir), "M  a.txt\n M keep.txt\n");
}

#[test]
fn discard_deleted_file_restores_it() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, bin) = (tmp.path().join("r"), tmp.path().join("bin"));
    init(&dir);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(&dir, "init");
    fs::remove_file(dir.join("a.txt")).unwrap();

    discard(&dir, "a.txt", false, &fake_trash(&bin)).unwrap();
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "one\n");
    assert!(!bin.exists(), "nothing to trash for a deleted file");
    assert_eq!(status(&dir), "");
}

#[test]
fn discard_untracked_file_and_dir() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, bin) = (tmp.path().join("r"), tmp.path().join("bin"));
    init(&dir);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(&dir, "init");
    fs::write(dir.join("new.txt"), "new\n").unwrap();
    fs::create_dir_all(dir.join("out/sub")).unwrap();
    fs::write(dir.join("out/sub/x.txt"), "x\n").unwrap();

    discard(&dir, "new.txt", true, &fake_trash(&bin)).unwrap();
    discard(&dir, "out/", true, &fake_trash(&bin)).unwrap();
    assert!(bin.join("new.txt").exists());
    assert!(bin.join("out/sub/x.txt").exists());
    assert_eq!(status(&dir), "");
}

#[test]
fn discard_refuses_when_state_changed() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, bin) = (tmp.path().join("r"), tmp.path().join("bin"));
    init(&dir);
    fs::write(dir.join("a.txt"), "one\n").unwrap();
    commit_all(&dir, "init");
    let trash = fake_trash(&bin);

    // 변경이 이미 없음
    assert!(discard(&dir, "a.txt", false, &trash).is_err());
    // untracked 로 봤는데 그새 add 됨
    fs::write(dir.join("new.txt"), "new\n").unwrap();
    git(&dir, &["add", "new.txt"]);
    assert!(discard(&dir, "new.txt", true, &trash).is_err());
    // 폴더 안에 staged 파일이 섞임
    fs::create_dir_all(dir.join("d")).unwrap();
    fs::write(dir.join("d/u.txt"), "u\n").unwrap();
    fs::write(dir.join("d/s.txt"), "s\n").unwrap();
    git(&dir, &["add", "d/s.txt"]);
    assert!(discard(&dir, "d/", true, &trash).is_err());
    // 추적 파일을 untracked 로 요청
    fs::write(dir.join("a.txt"), "two\n").unwrap();
    assert!(discard(&dir, "a.txt", true, &trash).is_err());
    // 저장소 밖 경로
    assert!(discard(&dir, "../x", true, &trash).is_err());
    assert!(discard(&dir, "/etc/hosts", false, &trash).is_err());
    assert!(!bin.exists(), "nothing may be trashed");
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "two\n");
}

#[test]
fn discard_refuses_conflicts() {
    let tmp = tempfile::tempdir().unwrap();
    let (dir, bin) = (tmp.path().join("r"), tmp.path().join("bin"));
    init(&dir);
    fs::write(dir.join("a.txt"), "base\n").unwrap();
    commit_all(&dir, "init");
    git(&dir, &["switch", "-q", "-c", "other"]);
    fs::write(dir.join("a.txt"), "other\n").unwrap();
    commit_all(&dir, "other");
    git(&dir, &["switch", "-q", "main"]);
    fs::write(dir.join("a.txt"), "main\n").unwrap();
    commit_all(&dir, "main");
    let out = Command::new("git")
        .args(["merge", "-q", "other"])
        .current_dir(&dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "T")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "T")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .unwrap();
    assert!(!out.status.success(), "merge should conflict");
    let err = discard(&dir, "a.txt", false, &fake_trash(&bin)).unwrap_err();
    assert!(err.to_string().contains("conflict"), "{err}");
    assert!(!bin.exists());
}
