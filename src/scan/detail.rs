//! 상세 화면용 데이터 (SPEC 3장, DESIGN 4장): 파일별 +/- 줄 수, activity_14d,
//! 파일 하나의 diff, stage 토글. 모두 worker 스레드에서 선택 저장소 하나에 대해서만 부른다.

// TODO(3단계 연결): app/worker 에서 쓰기 시작하면 지운다.
#![allow(dead_code)]

use std::{collections::HashMap, path::Path};

use anyhow::{bail, Context, Result};
use chrono::{Local, NaiveDate, TimeZone};
use git2::{Diff, DiffOptions, IndexEntry, IndexTime, Patch, Repository, Sort};

use super::repo::{RepoInfo, UnixTime};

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

    let n = diff.deltas().len();
    let mut out = Vec::new();
    for i in 0..n {
        let Some(patch) = Patch::from_diff(&diff, i)? else {
            continue;
        };
        if n > 1 {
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

#[cfg(test)]
#[path = "detail_tests.rs"]
mod tests;
