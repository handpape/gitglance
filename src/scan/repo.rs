//! RepoInfo 타입 (SPEC 3장)과 git2 로 채우는 [`collect`].

use std::path::{Path, PathBuf};

use git2::{BranchType, Oid, Repository, Status as GitStatus, StatusOptions};
use serde::Serialize;

/// 시각은 모두 유닉스 초(i64). 테스트·JSON 에서 다루기 쉽게.
pub type UnixTime = i64;

/// 저장소 하나의 스냅샷.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct RepoInfo {
    /// 폴더 이름
    pub name: String,
    /// 절대 경로
    pub path: PathBuf,
    /// 현재 브랜치. detached HEAD 면 `(detached a3f9c21)`
    pub branch: String,
    /// HEAD 가 detached 인지 (detached 면 upstream 없음을 unpushed 로 보지 않는다)
    pub detached: bool,
    /// 추적 원격 브랜치 이름 (예: `origin/main`)
    pub upstream: Option<String>,
    /// 원격이 하나라도 있는지. 없으면 Unpushed 로 보지 않고 `(local)` 표시
    pub has_remote: bool,
    pub ahead: usize,
    pub behind: usize,
    /// 추적 파일 변경 수 (staged + unstaged, 파일 단위 중복 제거)
    pub modified: usize,
    pub untracked: usize,
    pub conflicted: usize,
    /// 상세 화면용. 대시보드 스캔에서는 비어 있을 수 있다.
    pub staged: Vec<FileChange>,
    pub unstaged: Vec<FileChange>,
    pub stash_count: usize,
    /// 로컬 브랜치 전체 (현재 브랜치 포함)
    pub branches: Vec<BranchInfo>,
    /// 현재 브랜치에서 upstream 에 없는 커밋 (최대 20개, 최근 것부터)
    pub unpushed_commits: Vec<CommitInfo>,
    pub last_commit: Option<CommitInfo>,
    /// 마지막 커밋 시각과 작업 트리 파일 mtime 중 늦은 것
    pub last_activity: Option<UnixTime>,
    /// 최근 14일 일별 커밋 수 (index 0 = 13일 전, 13 = 오늘). 비싸서 선택 저장소만 계산할 수 있음
    pub activity_14d: Option<Vec<u32>>,
    /// 읽기 실패 메시지
    pub error: Option<String>,
}

/// 변경 파일 한 줄.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileChange {
    pub path: String,
    /// `M`, `A`, `D`, `R`, `??` 등
    pub code: String,
    /// 줄 수는 비싸서 나중에 채울 수 있다 (None = 아직 계산 안 함)
    pub additions: Option<usize>,
    pub deletions: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BranchInfo {
    pub name: String,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    /// 현재 HEAD 에 병합됐는지
    pub merged: bool,
    /// 현재 브랜치인지
    pub is_head: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommitInfo {
    /// 7자리 해시
    pub id: String,
    pub summary: String,
    pub time: UnixTime,
    pub files_changed: usize,
}

// ---------------------------------------------------------------------------
// git2 로 RepoInfo 채우기
// ---------------------------------------------------------------------------

/// 미push 커밋 목록 최대 개수 (SPEC 3장)
pub const MAX_UNPUSHED: usize = 20;

/// 저장소 하나를 읽는다. 실패해도 패닉하지 않고 `error: Some(msg)` 로 돌려준다.
pub fn collect(path: &Path) -> RepoInfo {
    match try_collect(path) {
        Ok(info) => info,
        Err(e) => error_info(path, e.message()),
    }
}

/// 이름·경로만 채운 에러 항목.
pub fn error_info(path: &Path, msg: &str) -> RepoInfo {
    RepoInfo {
        name: repo_name(path),
        path: path.to_path_buf(),
        error: Some(msg.to_string()),
        ..Default::default()
    }
}

fn repo_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn try_collect(path: &Path) -> Result<RepoInfo, git2::Error> {
    // 상위 폴더로 올라가며 찾지 않는다: 탐색에서 찾은 그 폴더만 연다.
    let mut repo = Repository::open_ext(
        path,
        git2::RepositoryOpenFlags::NO_SEARCH,
        std::iter::empty::<&std::ffi::OsStr>(),
    )?;
    let mut info = RepoInfo {
        name: repo_name(path),
        path: path.to_path_buf(),
        ..Default::default()
    };

    info.has_remote = !repo.remotes()?.is_empty();
    info.stash_count = count_stashes(&mut repo)?;

    let head_oid = read_head(&repo, &mut info)?;
    let upstream_oid = read_upstream(&repo, &mut info)?;

    if let (Some(local), Some(up)) = (head_oid, upstream_oid) {
        let (ahead, behind) = repo.graph_ahead_behind(local, up)?;
        info.ahead = ahead;
        info.behind = behind;
    }

    let mut latest_mtime = None;
    if !repo.is_bare() {
        latest_mtime = read_statuses(&repo, &mut info)?;
    }

    info.branches = read_branches(&repo, head_oid)?;

    if let Some(head) = head_oid {
        let commit = repo.find_commit(head)?;
        info.last_commit = Some(commit_info(&repo, &commit)?);
        info.unpushed_commits = read_unpushed(&repo, &info, head, upstream_oid)?;
    }

    let commit_time = info.last_commit.as_ref().map(|c| c.time);
    info.last_activity = match (commit_time, latest_mtime) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    };
    Ok(info)
}

fn count_stashes(repo: &mut Repository) -> Result<usize, git2::Error> {
    let mut n = 0;
    repo.stash_foreach(|_, _, _| {
        n += 1;
        true
    })?;
    Ok(n)
}

/// branch / detached 를 채우고 HEAD 커밋 oid 를 돌려준다 (커밋이 없으면 None).
fn read_head(repo: &Repository, info: &mut RepoInfo) -> Result<Option<Oid>, git2::Error> {
    match repo.head() {
        Ok(head) => {
            let oid = head.target();
            if repo.head_detached()? {
                info.detached = true;
                let short = oid.map(|o| short_id(&o)).unwrap_or_default();
                info.branch = format!("(detached {short})");
            } else {
                info.branch = head.shorthand().unwrap_or("HEAD").to_string();
            }
            Ok(oid)
        }
        // 커밋이 하나도 없는 새 저장소: HEAD 는 아직 없는 브랜치를 가리킨다
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => {
            let r = repo.find_reference("HEAD")?;
            let target = r.symbolic_target()?.unwrap_or("HEAD");
            info.branch = target.trim_start_matches("refs/heads/").to_string();
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// 현재 브랜치의 upstream 이름을 채우고 그 oid 를 돌려준다.
fn read_upstream(repo: &Repository, info: &mut RepoInfo) -> Result<Option<Oid>, git2::Error> {
    if info.detached {
        return Ok(None);
    }
    let Ok(branch) = repo.find_branch(&info.branch, BranchType::Local) else {
        return Ok(None); // unborn
    };
    match branch.upstream() {
        Ok(up) => {
            info.upstream = up.name()?.map(str::to_string);
            Ok(up.get().target())
        }
        // upstream 설정이 없거나, 설정은 있는데 원격 브랜치가 아직 없음
        Err(_) => Ok(None),
    }
}

/// 파일 상태를 세고, 변경 파일 중 가장 늦은 mtime 을 돌려준다.
fn read_statuses(repo: &Repository, info: &mut RepoInfo) -> Result<Option<UnixTime>, git2::Error> {
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .include_ignored(false)
        .renames_head_to_index(false);
    let statuses = repo.statuses(Some(&mut opts))?;
    let workdir = repo.workdir().map(Path::to_path_buf);
    let mut latest = None;

    for entry in statuses.iter() {
        let s = entry.status();
        let Ok(path) = entry.path() else { continue }; // UTF-8 아닌 경로
        let path = path.to_string();

        if s.is_conflicted() {
            info.conflicted += 1;
            info.unstaged.push(change(&path, "U"));
        } else if s.is_wt_new() {
            info.untracked += 1;
            info.unstaged.push(change(&path, "??"));
        } else {
            let staged = index_code(s);
            let unstaged = worktree_code(s);
            if staged.is_some() || unstaged.is_some() {
                info.modified += 1;
            }
            if let Some(c) = staged {
                info.staged.push(change(&path, c));
            }
            if let Some(c) = unstaged {
                info.unstaged.push(change(&path, c));
            }
        }

        if let Some(wd) = &workdir {
            if let Some(t) = mtime(&wd.join(&path)) {
                latest = Some(latest.map_or(t, |l: UnixTime| l.max(t)));
            }
        }
    }
    Ok(latest)
}

fn index_code(s: GitStatus) -> Option<&'static str> {
    if s.is_index_new() {
        Some("A")
    } else if s.is_index_modified() {
        Some("M")
    } else if s.is_index_deleted() {
        Some("D")
    } else if s.is_index_renamed() {
        Some("R")
    } else if s.is_index_typechange() {
        Some("T")
    } else {
        None
    }
}

fn worktree_code(s: GitStatus) -> Option<&'static str> {
    if s.is_wt_modified() {
        Some("M")
    } else if s.is_wt_deleted() {
        Some("D")
    } else if s.is_wt_renamed() {
        Some("R")
    } else if s.is_wt_typechange() {
        Some("T")
    } else {
        None
    }
}

fn change(path: &str, code: &str) -> FileChange {
    FileChange {
        path: path.to_string(),
        code: code.to_string(),
        additions: None,
        deletions: None,
    }
}

fn mtime(path: &Path) -> Option<UnixTime> {
    // 삭제된 파일은 mtime 이 없다 (symlink 는 링크 자체 시각)
    let meta = std::fs::symlink_metadata(path).ok()?;
    let t = meta.modified().ok()?;
    let secs = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    i64::try_from(secs).ok()
}

fn read_branches(repo: &Repository, head: Option<Oid>) -> Result<Vec<BranchInfo>, git2::Error> {
    let mut out = Vec::new();
    for item in repo.branches(Some(BranchType::Local))? {
        let (branch, _) = item?;
        let Some(name) = branch.name()?.map(str::to_string) else {
            continue; // UTF-8 아닌 이름
        };
        let oid = branch.get().target();
        let (upstream, up_oid) = match branch.upstream() {
            Ok(up) => (up.name()?.map(str::to_string), up.get().target()),
            Err(_) => (None, None),
        };
        let (ahead, behind) = match (oid, up_oid) {
            (Some(a), Some(b)) => repo.graph_ahead_behind(a, b)?,
            _ => (0, 0),
        };
        let merged = match (head, oid) {
            (Some(h), Some(b)) => h == b || repo.graph_descendant_of(h, b)?,
            _ => false,
        };
        out.push(BranchInfo {
            name,
            upstream,
            ahead,
            behind,
            merged,
            is_head: branch.is_head(),
        });
    }
    Ok(out)
}

/// upstream 이 있으면 upstream 에 없는 커밋. 없으면 (원격이 있고 detached 가 아닐 때)
/// 어느 원격 브랜치에도 없는 커밋. 원격이 없으면 빈 목록.
fn read_unpushed(
    repo: &Repository,
    info: &RepoInfo,
    head: Oid,
    upstream: Option<Oid>,
) -> Result<Vec<CommitInfo>, git2::Error> {
    let mut walk = repo.revwalk()?;
    walk.push(head)?;
    match upstream {
        Some(up) => walk.hide(up)?,
        None if info.has_remote && !info.detached => walk.hide_glob("refs/remotes/*")?,
        None => return Ok(Vec::new()),
    }
    let mut out = Vec::new();
    for oid in walk.take(MAX_UNPUSHED) {
        let commit = repo.find_commit(oid?)?;
        out.push(commit_info(repo, &commit)?);
    }
    Ok(out)
}

pub(super) fn commit_info(
    repo: &Repository,
    commit: &git2::Commit<'_>,
) -> Result<CommitInfo, git2::Error> {
    // 첫 부모와 비교한 변경 파일 수 (루트 커밋은 빈 트리와 비교). rename 탐지는 안 함.
    let tree = commit.tree()?;
    let parent_tree = match commit.parent(0) {
        Ok(p) => Some(p.tree()?),
        Err(_) => None,
    };
    let diff = repo.diff_tree_to_tree(parent_tree.as_ref(), Some(&tree), None)?;
    Ok(CommitInfo {
        id: short_id(&commit.id()),
        summary: commit.summary().ok().flatten().unwrap_or("").to_string(),
        time: commit.time().seconds(),
        files_changed: diff.deltas().len(),
    })
}

pub(super) fn short_id(oid: &Oid) -> String {
    oid.to_string()[..7].to_string()
}
