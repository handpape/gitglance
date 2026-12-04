//! RepoInfo 타입 (SPEC 3장). git2 수집 로직은 2단계에서 이 파일에 추가한다.

use std::path::PathBuf;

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
