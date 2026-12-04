//! 상태 판정 (SPEC 4장): STATUS 칸의 대표 상태, Stale 플래그, 필터 탭 포함 여부.

use serde::Serialize;

use super::repo::{RepoInfo, UnixTime};

/// 우선순위 순서로 선언 (위가 급함). `Ord` 로 정렬에 그대로 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Error,
    Conflict,
    Dirty,
    Unpushed,
    Behind,
    Idle,
    Clean,
}

impl Status {
    /// 우선순위 숫자 (0 이 가장 급함)
    pub fn priority(self) -> u8 {
        self as u8
    }

    /// 기호 (색만으로 구분하지 않기 위해 항상 붙인다)
    pub fn symbol(self) -> &'static str {
        match self {
            Status::Error => "!",
            Status::Conflict => "‼",
            Status::Dirty => "✎",
            Status::Unpushed => "↑",
            Status::Behind => "↓",
            Status::Idle => "◌",
            Status::Clean => "✓",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Status::Error => "error",
            Status::Conflict => "conflict",
            Status::Dirty => "dirty",
            Status::Unpushed => "unpushed",
            Status::Behind => "behind",
            Status::Idle => "idle",
            Status::Clean => "clean",
        }
    }

    /// STATUS 칸 표시 문자열, 예: `✎ dirty`
    pub fn label(self) -> String {
        format!("{} {}", self.symbol(), self.word())
    }
}

/// 현재 브랜치에 upstream 이 없어서 push 가 필요한지 (원격이 있고 detached 가 아닐 때만).
pub fn current_branch_unpublished(repo: &RepoInfo) -> bool {
    repo.has_remote && !repo.detached && repo.upstream.is_none()
}

/// 대표 상태 하나. `stale` 은 [`is_stale`] 결과.
pub fn status(repo: &RepoInfo, stale: bool) -> Status {
    if repo.error.is_some() {
        Status::Error
    } else if repo.conflicted > 0 {
        Status::Conflict
    } else if repo.modified + repo.untracked > 0 {
        Status::Dirty
    } else if repo.ahead > 0 || current_branch_unpublished(repo) {
        Status::Unpushed
    } else if repo.behind > 0 {
        Status::Behind
    } else if stale {
        Status::Idle
    } else {
        Status::Clean
    }
}

/// `last_activity` 가 `stale_days` 일보다 오래됐는지. 정확히 `stale_days` 일이면 stale 아님.
/// 활동 시각을 모르면 (커밋 없음 등) stale 로 보지 않는다.
pub fn is_stale(repo: &RepoInfo, now: UnixTime, stale_days: u32) -> bool {
    match repo.last_activity {
        Some(t) => now - t > i64::from(stale_days) * 86_400,
        None => false,
    }
}

/// 탭 2 Dirty
pub fn in_dirty_tab(repo: &RepoInfo) -> bool {
    repo.modified + repo.untracked + repo.conflicted > 0
}

/// 탭 3 Unpushed: ahead > 0, 또는 upstream 없는 로컬 브랜치가 하나라도 있음 (원격이 있을 때).
pub fn in_unpushed_tab(repo: &RepoInfo) -> bool {
    repo.ahead > 0
        || current_branch_unpublished(repo)
        || (repo.has_remote && repo.branches.iter().any(|b| b.upstream.is_none()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::repo::BranchInfo;

    const DAY: i64 = 86_400;
    const NOW: i64 = 1_800_000_000;

    fn clean() -> RepoInfo {
        RepoInfo {
            name: "r".into(),
            branch: "main".into(),
            upstream: Some("origin/main".into()),
            has_remote: true,
            last_activity: Some(NOW - DAY),
            ..Default::default()
        }
    }

    fn branch(name: &str, upstream: Option<&str>) -> BranchInfo {
        BranchInfo {
            name: name.into(),
            upstream: upstream.map(Into::into),
            ahead: 0,
            behind: 0,
            merged: false,
            is_head: false,
        }
    }

    #[test]
    fn clean_repo() {
        assert_eq!(status(&clean(), false), Status::Clean);
    }

    #[test]
    fn priority_order() {
        let mut r = clean();
        r.behind = 1;
        assert_eq!(status(&r, true), Status::Behind);
        r.ahead = 1;
        assert_eq!(status(&r, true), Status::Unpushed);
        r.untracked = 1;
        assert_eq!(status(&r, true), Status::Dirty);
        r.conflicted = 1;
        assert_eq!(status(&r, true), Status::Conflict);
        r.error = Some("boom".into());
        assert_eq!(status(&r, true), Status::Error);
    }

    #[test]
    fn dirty_counts_modified_or_untracked() {
        let mut r = clean();
        r.modified = 2;
        assert_eq!(status(&r, false), Status::Dirty);
        let mut r = clean();
        r.untracked = 1;
        assert_eq!(status(&r, false), Status::Dirty);
    }

    #[test]
    fn idle_only_when_otherwise_clean() {
        assert_eq!(status(&clean(), true), Status::Idle);
        let mut r = clean();
        r.behind = 1;
        assert_eq!(status(&r, true), Status::Behind);
    }

    #[test]
    fn no_upstream_with_remote_is_unpushed() {
        let mut r = clean();
        r.upstream = None;
        assert_eq!(status(&r, false), Status::Unpushed);
        assert!(in_unpushed_tab(&r));
    }

    #[test]
    fn no_upstream_and_no_remote_is_not_unpushed() {
        let mut r = clean();
        r.upstream = None;
        r.has_remote = false;
        r.branches = vec![branch("main", None), branch("feat", None)];
        assert_eq!(status(&r, false), Status::Clean);
        assert!(!in_unpushed_tab(&r));
    }

    #[test]
    fn detached_head_without_upstream_is_not_unpushed() {
        let mut r = clean();
        r.upstream = None;
        r.detached = true;
        r.branch = "(detached a3f9c21)".into();
        assert_eq!(status(&r, false), Status::Clean);
    }

    #[test]
    fn other_branch_without_upstream_goes_to_unpushed_tab_only() {
        let mut r = clean();
        r.branches = vec![branch("main", Some("origin/main")), branch("feat", None)];
        assert_eq!(status(&r, false), Status::Clean);
        assert!(in_unpushed_tab(&r));
    }

    #[test]
    fn stale_boundary_is_strictly_older() {
        let mut r = clean();
        r.last_activity = Some(NOW - 21 * DAY);
        assert!(!is_stale(&r, NOW, 21));
        r.last_activity = Some(NOW - 21 * DAY - 1);
        assert!(is_stale(&r, NOW, 21));
        r.last_activity = Some(NOW - 20 * DAY);
        assert!(!is_stale(&r, NOW, 21));
    }

    #[test]
    fn unknown_activity_is_not_stale() {
        let mut r = clean();
        r.last_activity = None;
        assert!(!is_stale(&r, NOW, 21));
    }

    #[test]
    fn dirty_tab_includes_conflicts() {
        let mut r = clean();
        assert!(!in_dirty_tab(&r));
        r.conflicted = 1;
        assert!(in_dirty_tab(&r));
    }

    #[test]
    fn labels() {
        assert_eq!(Status::Dirty.label(), "✎ dirty");
        assert_eq!(Status::Error.label(), "! error");
        assert_eq!(Status::Conflict.label(), "‼ conflict");
        assert_eq!(Status::Clean.priority(), 6);
    }
}
