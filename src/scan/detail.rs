//! 상세 화면용 데이터 (SPEC 3장, DESIGN 4장): 파일별 +/- 줄 수, activity_14d,
//! 파일 하나의 diff, stage 토글. 모두 worker 스레드에서 선택 저장소 하나에 대해서만 부른다.

use std::{collections::HashMap, path::Path};

use anyhow::{bail, Context, Result};
use chrono::{Local, NaiveDate, TimeZone};
use git2::{Diff, DiffOptions, IndexEntry, IndexTime, Patch, Repository, Sort};

use super::repo::{CommitInfo, RepoInfo, UnixTime};

/// diff 줄 종류. UI 색을 고르는 데 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    /// 안내 줄 ("binary file", "\ No newline at end of file", 여러 파일일 때 파일 경로)
    Meta,
    /// `@@ -a,b +c,d @@ ...`
    Hunk,
    Context,
    Add,
    Del,
}

/// diff 한 줄. `text` 에 끝 개행은 없다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
}

/// activity 칸 수 (index 0 = 13일 전, 13 = 오늘)
pub const ACTIVITY_DAYS: usize = 14;

/// 이보다 큰 파일은 바이너리로 보고 줄을 세지 않는다 (libgit2 `max_size`).
const MAX_TEXT_SIZE: i64 = 4 * 1024 * 1024;

/// 줄 수를 셀 파일(diff delta) 최대 개수. 거대한 untracked 폴더에서 멈추지 않게.
const MAX_COUNTED_FILES: usize = 2000;

/// 줄 수 결과: Some((추가, 삭제)) 또는 바이너리·미계산이면 None.
type LineCount = Option<(usize, usize)>;

fn open(path: &Path) -> Result<Repository> {
    Repository::open_ext(
        path,
        git2::RepositoryOpenFlags::NO_SEARCH,
        std::iter::empty::<&std::ffi::OsStr>(),
    )
    .with_context(|| format!("cannot open repository: {}", path.display()))
}

/// HEAD 트리. 커밋이 없으면 None.
fn head_tree(repo: &Repository) -> Result<Option<git2::Tree<'_>>> {
    match repo.head() {
        Ok(head) => Ok(Some(head.peel_to_tree()?)),
        Err(e)
            if e.code() == git2::ErrorCode::UnbornBranch
                || e.code() == git2::ErrorCode::NotFound =>
        {
            Ok(None)
        }
        Err(e) => Err(e.into()),
    }
}

fn base_opts() -> DiffOptions {
    let mut o = DiffOptions::new();
    o.max_size(MAX_TEXT_SIZE).context_lines(3);
    o
}

/// index ↔ workdir diff. untracked 파일 내용까지 (폴더는 안쪽까지) 포함.
fn workdir_diff<'r>(repo: &'r Repository, pathspec: Option<&str>) -> Result<Diff<'r>> {
    let mut o = base_opts();
    o.include_untracked(true)
        .recurse_untracked_dirs(true)
        .show_untracked_content(true);
    if let Some(p) = pathspec {
        add_pathspec(&mut o, p);
    }
    Ok(repo.diff_index_to_workdir(None, Some(&mut o))?)
}

/// HEAD ↔ index diff (커밋이 없으면 빈 트리 ↔ index).
fn staged_diff<'r>(repo: &'r Repository, pathspec: Option<&str>) -> Result<Diff<'r>> {
    let tree = head_tree(repo)?;
    let mut o = base_opts();
    if let Some(p) = pathspec {
        add_pathspec(&mut o, p);
    }
    Ok(repo.diff_tree_to_index(tree.as_ref(), None, Some(&mut o))?)
}

/// 파일 하나(또는 `dir/` 로 끝나는 untracked 폴더)만 고른다. glob 해석은 끈다.
fn add_pathspec(o: &mut DiffOptions, path: &str) {
    if let Some(dir) = path.strip_suffix('/') {
        // 폴더: 접두어로 맞춘다 (pathspec 은 폴더 이름이면 안쪽 전체)
        o.pathspec(dir);
    } else {
        o.pathspec(path);
    }
    o.disable_pathspec_match(true);
}

fn delta_path(delta: &git2::DiffDelta<'_>) -> Option<String> {
    delta
        .new_file()
        .path()
        .or_else(|| delta.old_file().path())
        .map(|p| p.to_string_lossy().into_owned())
}

/// diff 의 파일별 줄 수.
fn line_counts(diff: &Diff<'_>) -> Result<HashMap<String, LineCount>> {
    let mut out = HashMap::new();
    for i in 0..diff.deltas().len().min(MAX_COUNTED_FILES) {
        let Some(delta) = diff.get_delta(i) else {
            continue;
        };
        let Some(path) = delta_path(&delta) else {
            continue;
        };
        let count = match Patch::from_diff(diff, i)? {
            Some(patch) if !patch.delta().flags().is_binary() => {
                let (_, add, del) = patch.line_stats()?;
                Some((add, del))
            }
            _ => None,
        };
        out.insert(path, count);
    }
    Ok(out)
}

/// `info.staged`/`info.unstaged` 의 additions/deletions 와 `info.activity_14d` 를 채운다.
///
/// untracked(`??`) 는 additions = 파일 줄 수, deletions = 0. untracked 폴더(`dir/`)는 안쪽 텍스트
/// 파일 줄 수의 합. 바이너리(또는 너무 큰 파일)는 None.
pub fn fill_detail(info: &mut RepoInfo, now: UnixTime) -> Result<()> {
    let repo = open(&info.path)?;

    if !repo.is_bare() {
        let staged = line_counts(&staged_diff(&repo, None)?)?;
        for f in &mut info.staged {
            if let Some((a, d)) = staged.get(&f.path).copied().flatten() {
                f.additions = Some(a);
                f.deletions = Some(d);
            }
        }

        let unstaged = line_counts(&workdir_diff(&repo, None)?)?;
        for f in &mut info.unstaged {
            let count = match f.path.strip_suffix('/') {
                // untracked 폴더: 안쪽 파일 합 (텍스트가 하나도 없으면 None)
                Some(_) => sum_under(&unstaged, &f.path),
                None => unstaged.get(&f.path).copied().flatten(),
            };
            if let Some((a, d)) = count {
                f.additions = Some(a);
                f.deletions = Some(d);
            }
        }
    }

    info.activity_14d = Some(activity_14d(&repo, now)?);
    Ok(())
}

fn sum_under(counts: &HashMap<String, LineCount>, prefix: &str) -> LineCount {
    let mut sum: LineCount = None;
    for (path, c) in counts {
        if let (true, Some((a, d))) = (path.starts_with(prefix), c) {
            let (sa, sd) = sum.unwrap_or((0, 0));
            sum = Some((sa + a, sd + d));
        }
    }
    sum
}

fn local_date(t: UnixTime) -> Option<NaiveDate> {
    Local.timestamp_opt(t, 0).earliest().map(|d| d.date_naive())
}

/// 모든 로컬 브랜치(+ detached HEAD)에서 도달 가능한 커밋을 중복 없이 로컬 날짜별로 센다.
/// 커밋 시각(committer)순으로 걸으며 14일 창보다 오래된 커밋을 만나면 멈춘다.
fn activity_14d(repo: &Repository, now: UnixTime) -> Result<Vec<u32>> {
    let mut days = vec![0u32; ACTIVITY_DAYS];
    let Some(today) = local_date(now) else {
        return Ok(days);
    };
    let mut walk = repo.revwalk()?;
    walk.set_sorting(Sort::TIME)?;
    walk.push_glob("refs/heads/*")?;
    if repo.head_detached().unwrap_or(false) {
        if let Ok(oid) = repo.refname_to_id("HEAD") {
            walk.push(oid)?;
        }
    }
    for oid in walk {
        let commit = repo.find_commit(oid?)?;
        let Some(date) = local_date(commit.time().seconds()) else {
            continue;
        };
        let ago = (today - date).num_days();
        if ago >= ACTIVITY_DAYS as i64 {
            break; // 시간순이므로 이후는 모두 더 오래됨
        }
        if ago >= 0 {
            days[ACTIVITY_DAYS - 1 - ago as usize] += 1;
        }
    }
    Ok(days)
}

/// 파일 하나의 diff. `staged` 면 HEAD↔index, 아니면 index↔workdir (untracked 는 전체가 Add).
/// 바이너리는 Meta 한 줄 "binary file". untracked 폴더처럼 파일이 여럿이면 파일마다 경로 Meta 줄을 앞에 둔다.
pub fn file_diff(repo_path: &Path, file: &str, staged: bool) -> Result<Vec<DiffLine>> {
    let repo = open(repo_path)?;
    if repo.is_bare() {
        bail!("bare repository has no working tree");
    }
    let diff = if staged {
        staged_diff(&repo, Some(file))?
    } else {
        workdir_diff(&repo, Some(file))?
    };

    diff_lines(&diff, false)
}

/// diff 전체를 DiffLine 목록으로. 파일이 여럿이거나 `always_path` 면 파일마다 경로 Meta 줄을 앞에 둔다.
fn diff_lines(diff: &Diff<'_>, always_path: bool) -> Result<Vec<DiffLine>> {
    let n = diff.deltas().len();
    let mut out = Vec::new();
    for i in 0..n {
        let Some(patch) = Patch::from_diff(diff, i)? else {
            continue;
        };
        if n > 1 || always_path {
            out.push(meta(delta_path(&patch.delta()).unwrap_or_default()));
        }
        if patch.delta().flags().is_binary() {
            out.push(meta("binary file".into()));
            continue;
        }
        for h in 0..patch.num_hunks() {
            let (hunk, lines) = patch.hunk(h)?;
            out.push(DiffLine {
                kind: DiffLineKind::Hunk,
                old_no: None,
                new_no: None,
                text: clean(hunk.header()),
            });
            for l in 0..lines {
                let line = patch.line_in_hunk(h, l)?;
                let kind = match line.origin() {
                    '+' => DiffLineKind::Add,
                    '-' => DiffLineKind::Del,
                    ' ' => DiffLineKind::Context,
                    // '=', '>', '<': 끝 개행 없음 표시
                    _ => {
                        out.push(meta("\\ No newline at end of file".into()));
                        continue;
                    }
                };
                out.push(DiffLine {
                    kind,
                    old_no: line.old_lineno(),
                    new_no: line.new_lineno(),
                    text: clean(line.content()),
                });
            }
        }
    }
    Ok(out)
}

fn meta(text: String) -> DiffLine {
    DiffLine {
        kind: DiffLineKind::Meta,
        old_no: None,
        new_no: None,
        text,
    }
}

/// 끝 개행(`\n`, `\r\n`)을 떼고 UTF-8 로 (깨진 바이트는 대체 문자).
fn clean(bytes: &[u8]) -> String {
    let s = String::from_utf8_lossy(bytes);
    s.trim_end_matches('\n').trim_end_matches('\r').to_string()
}

/// stage 토글 (git2 index).
///
/// - `currently_staged == false`: 작업 트리 내용을 index 에 추가 (`git add`). 작업 트리에서 지워진
///   파일은 index 에서 제거. untracked 폴더(`dir/`)는 안쪽 전체를 추가 (.gitignore 반영).
/// - `currently_staged == true`: index 를 HEAD 상태로 되돌림 (`git reset -- file`). HEAD 에 없던 파일
///   (커밋이 없는 저장소 포함)은 index 에서 제거.
pub fn toggle_stage(repo_path: &Path, file: &str, currently_staged: bool) -> Result<()> {
    let repo = open(repo_path)?;
    let Some(workdir) = repo.workdir().map(Path::to_path_buf) else {
        bail!("bare repository has no working tree");
    };
    let mut index = repo.index()?;
    index.read(false)?;

    if currently_staged {
        let tree = head_tree(&repo)?;
        // `dir/` 면 index 에서 그 아래 파일 전부
        let paths: Vec<String> = if file.ends_with('/') {
            index
                .iter()
                .map(|e| String::from_utf8_lossy(&e.path).into_owned())
                .filter(|p| p.starts_with(file))
                .collect()
        } else {
            vec![file.to_string()]
        };
        for path in paths {
            let entry = match &tree {
                Some(t) => t.get_path(Path::new(&path)).ok(),
                None => None,
            };
            match entry {
                Some(e) if e.kind() == Some(git2::ObjectType::Blob) => {
                    index.add(&index_entry_from_tree(&path, e.id(), e.filemode()))?;
                }
                _ => index.remove_path(Path::new(&path))?,
            }
        }
    } else {
        let on_disk = std::fs::symlink_metadata(workdir.join(file));
        match on_disk {
            Ok(meta) if meta.is_dir() => {
                let dir = file.trim_end_matches('/');
                index.add_all([dir], git2::IndexAddOption::DEFAULT, None)?;
            }
            Ok(_) => index.add_path(Path::new(file))?,
            Err(_) => index.remove_path(Path::new(file))?,
        }
    }
    index.write().context("cannot write index")?;
    Ok(())
}

/// HEAD 트리 항목으로 index 항목을 만든다. stat 정보는 0 → 다음 status 때 내용으로 비교된다.
fn index_entry_from_tree(path: &str, id: git2::Oid, mode: i32) -> IndexEntry {
    let zero = IndexTime::new(0, 0);
    IndexEntry {
        ctime: zero,
        mtime: zero,
        dev: 0,
        ino: 0,
        mode: mode as u32,
        uid: 0,
        gid: 0,
        file_size: 0,
        id,
        // 하위 12비트 = 경로 길이 (0xFFF 이상이면 0xFFF)
        flags: path.len().min(0xFFF) as u16,
        flags_extended: 0,
        path: path.as_bytes().to_vec(),
    }
}

// ---------------------------------------------------------------------------
// 7단계: unstaged 변경 버리기
// ---------------------------------------------------------------------------

/// 선택한 unstaged 파일의 변경을 버린다 (SPEC 5장 `x`). 지우지 않고 `trash` 로 넘긴다.
///
/// - `untracked == true`: 파일·폴더(`dir/`)를 `trash` 로 옮기기만. 그 경로 아래에 추적 중이거나
///   staged 된 파일이 하나라도 있으면 거부.
/// - `untracked == false`: 작업 트리의 지금 파일을 `trash` 로 옮긴 뒤(지워진 파일이면 건너뜀)
///   index 내용으로 되살린다 (`git restore --worktree`). staged 부분은 그대로 남는다.
///
/// 실행 직전에 그 경로가 여전히 같은 상태(unstaged 변경 / untracked)인지 다시 보고 아니면 Err.
/// 충돌 파일은 거부. 경로는 저장소 안 상대 경로만 받는다 (`..`·절대 경로 거부).
pub fn discard(
    repo_path: &Path,
    file: &str,
    untracked: bool,
    trash: &dyn Fn(&Path) -> Result<()>,
) -> Result<()> {
    let rel = Path::new(file.trim_end_matches('/'));
    if file.is_empty()
        || rel
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        bail!("invalid path: {file}");
    }
    let repo = open(repo_path)?;
    let Some(workdir) = repo.workdir().map(Path::to_path_buf) else {
        bail!("bare repository has no working tree");
    };
    let abs = workdir.join(rel);
    let on_disk = std::fs::symlink_metadata(&abs).is_ok();

    let mut opts = git2::StatusOptions::new();
    opts.pathspec(rel)
        .disable_pathspec_match(true)
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    let statuses = repo.statuses(Some(&mut opts))?;
    // 폴더면 그 아래 항목들, 파일이면 그 파일 하나
    let entries: Vec<git2::Status> = statuses
        .iter()
        .filter(|e| {
            e.path()
                .is_ok_and(|p| Path::new(p).starts_with(rel))
        })
        .map(|e| e.status())
        .collect();

    if untracked {
        if entries.is_empty() || !on_disk {
            bail!("{file} is no longer untracked");
        }
        if entries.iter().any(|s| *s != git2::Status::WT_NEW) {
            bail!("{file} now contains tracked or staged files — not discarded");
        }
        // 폴더 안의 .gitignore 된 파일도 같이 휴지통으로 간다 (폴더째 옮기므로)
        return trash(&abs).with_context(|| format!("cannot move {file} to the Trash"));
    }

    let [status] = entries.as_slice() else {
        bail!("{file} has no unstaged changes");
    };
    if status.is_conflicted() {
        bail!("{file} has conflicts — resolve them in lazygit");
    }
    let wt = git2::Status::WT_MODIFIED
        | git2::Status::WT_DELETED
        | git2::Status::WT_TYPECHANGE
        | git2::Status::WT_RENAMED;
    if !status.intersects(wt) {
        bail!("{file} has no unstaged changes");
    }
    if on_disk {
        trash(&abs).with_context(|| format!("cannot move {file} to the Trash"))?;
    }
    let mut co = git2::build::CheckoutBuilder::new();
    co.force().disable_pathspec_match(true).path(rel);
    repo.checkout_index(None, Some(&mut co))
        .with_context(|| format!("moved {file} to the Trash but could not restore it"))?;
    Ok(())
}

/// macOS 휴지통으로 옮긴다. Finder 대신 NSFileManager 를 써서 자동화 권한을 묻지 않는다
/// (대신 Finder 의 "되돌리기"는 안 되고 휴지통에서 끌어내야 한다).
pub fn move_to_trash(path: &Path) -> Result<()> {
    let mut ctx = trash::TrashContext::default();
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        ctx.set_delete_method(DeleteMethod::NsFileManager);
    }
    ctx.delete(path).map_err(|e| anyhow::anyhow!("{e}"))
}

// ---------------------------------------------------------------------------
// 6단계: 커밋, stash, 최근 커밋
// ---------------------------------------------------------------------------

/// stash 하나. `index` 는 `stash@{index}` 의 번호 (0 = 가장 최근).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashEntry {
    pub index: usize,
    pub message: String,
    pub time: UnixTime,
}

/// staged(index) 내용으로 커밋하고 새 커밋의 7자리 해시를 돌려준다.
///
/// 메시지는 앞뒤 공백을 떼고 비면 Err. staged 변경이 없거나, 충돌이 남았거나, 병합·rebase 등
/// 진행 중이면 Err. author/committer 는 저장소 설정(`user.name`/`user.email`). 첫 커밋도 지원.
/// hook 은 실행하지 않는다 (git2).
pub fn commit(repo_path: &Path, message: &str) -> Result<String> {
    let message = message.trim();
    if message.is_empty() {
        bail!("empty commit message");
    }
    let repo = open(repo_path)?;
    if repo.is_bare() {
        bail!("bare repository has no working tree");
    }
    let mut index = repo.index()?;
    index.read(false)?;
    if index.has_conflicts() {
        bail!("resolve merge conflicts first");
    }
    if repo.state() != git2::RepositoryState::Clean {
        // 병합 커밋(부모 둘)·rebase 계속은 git 으로 (여기서 부모 하나로 만들면 안 됨)
        bail!("{:?} in progress, finish it with git", repo.state());
    }

    let parent = match repo.head() {
        Ok(head) => Some(head.peel_to_commit()?),
        Err(e)
            if e.code() == git2::ErrorCode::UnbornBranch
                || e.code() == git2::ErrorCode::NotFound =>
        {
            None
        }
        Err(e) => return Err(e.into()),
    };
    let tree_id = index.write_tree()?;
    let nothing_staged = match &parent {
        Some(p) => p.tree_id() == tree_id,
        None => index.is_empty(),
    };
    if nothing_staged {
        bail!("nothing staged");
    }

    let sig = repo
        .signature()
        .map_err(|_| anyhow::anyhow!("set user.name and user.email in git config"))?;
    let tree = repo.find_tree(tree_id)?;
    let parents: Vec<&git2::Commit<'_>> = parent.iter().collect();
    // "HEAD" 를 주면 unborn 브랜치도 그 이름으로 만들어진다
    let oid = repo
        .commit(Some("HEAD"), &sig, &sig, message, &tree, &parents)
        .context("commit failed")?;
    Ok(super::repo::short_id(&oid))
}

/// stash 목록. 최근 것이 index 0 (`git stash list` 순서).
pub fn stash_list(repo_path: &Path) -> Result<Vec<StashEntry>> {
    let mut repo = open(repo_path)?;
    let mut ids = Vec::new();
    repo.stash_foreach(|i, msg, oid| {
        ids.push((i, msg.to_string(), *oid));
        true
    })?;
    let mut out = Vec::with_capacity(ids.len());
    for (index, message, oid) in ids {
        let time = repo.find_commit(oid)?.time().seconds();
        out.push(StashEntry {
            index,
            message,
            time,
        });
    }
    Ok(out)
}

/// stash 하나의 diff: stash 커밋의 첫 부모(stash 할 때의 HEAD) ↔ stash 트리 (작업 트리 변경분).
/// untracked 로 stash 한 파일(셋째 부모)은 넣지 않는다. 파일마다 경로 Meta 줄로 시작한다.
pub fn stash_diff(repo_path: &Path, index: usize) -> Result<Vec<DiffLine>> {
    let repo = open(repo_path)?;
    let oid = stash_oid(&repo, index).with_context(|| format!("no stash@{{{index}}}"))?;
    let stash = repo.find_commit(oid)?;
    let parent_tree = stash.parent(0)?.tree()?;
    let tree = stash.tree()?;
    let mut o = base_opts();
    let diff = repo.diff_tree_to_tree(Some(&parent_tree), Some(&tree), Some(&mut o))?;
    diff_lines(&diff, true)
}

/// `stash@{index}` 커밋 id (reflog 에서).
fn stash_oid(repo: &Repository, index: usize) -> Option<git2::Oid> {
    let reflog = repo.reflog("refs/stash").ok()?;
    reflog.get(index).map(|e| e.id_new())
}

/// HEAD 에서 시작하는 최근 커밋 `limit` 개 (최근 것부터, 첫 부모만 따라가지 않고 `git log` 처럼
/// 시간순, 자식은 항상 부모보다 앞). files_changed 는 첫 부모 대비 (루트 커밋은 트리 전체). 커밋이 없으면 빈 목록.
pub fn recent_commits(repo_path: &Path, limit: usize) -> Result<Vec<CommitInfo>> {
    let repo = open(repo_path)?;
    let head = match repo.head() {
        Ok(h) => h.peel_to_commit()?.id(),
        Err(e)
            if e.code() == git2::ErrorCode::UnbornBranch
                || e.code() == git2::ErrorCode::NotFound =>
        {
            return Ok(Vec::new());
        }
        Err(e) => return Err(e.into()),
    };
    let mut walk = repo.revwalk()?;
    // 같은 초의 커밋도 자식이 부모보다 먼저 오게
    walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
    walk.push(head)?;
    let mut out = Vec::new();
    for oid in walk.take(limit) {
        let c = repo.find_commit(oid?)?;
        out.push(super::repo::commit_info(&repo, &c)?);
    }
    Ok(out)
}

#[cfg(test)]
#[path = "detail_tests.rs"]
mod tests;
