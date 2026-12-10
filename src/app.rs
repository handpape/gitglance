//! App 상태 + update(Action). 순수 로직, UI 없음.

use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
};

use crate::{
    action::{Action, KeyContext},
    scan::{
        detail::{DiffLine, DiffLineKind},
        display_path,
        repo::{CommitInfo, FileChange, RepoInfo, UnixTime, WorktreeInfo},
        status::{self, Status},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    Detail,
}

/// 상세 화면 탭
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailTab {
    Changes,
    Branches,
    Commits,
    Stash,
    Worktrees,
}

impl DetailTab {
    pub const ALL: [DetailTab; 5] = [
        DetailTab::Changes,
        DetailTab::Branches,
        DetailTab::Commits,
        DetailTab::Stash,
        DetailTab::Worktrees,
    ];

    pub fn title(self) -> &'static str {
        match self {
            DetailTab::Changes => "1 Changes",
            DetailTab::Branches => "2 Branches",
            DetailTab::Commits => "3 Commits",
            DetailTab::Stash => "4 Stash",
            DetailTab::Worktrees => "5 Worktrees",
        }
    }
}

/// 상세 화면 Changes 탭의 패널 (`⇥` 순환 순서)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Unstaged,
    Staged,
    Branches,
    Diff,
}

impl Panel {
    pub fn next(self) -> Self {
        match self {
            Panel::Unstaged => Panel::Staged,
            Panel::Staged => Panel::Branches,
            Panel::Branches => Panel::Diff,
            Panel::Diff => Panel::Unstaged,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Panel::Unstaged => Panel::Diff,
            Panel::Staged => Panel::Unstaged,
            Panel::Branches => Panel::Staged,
            Panel::Diff => Panel::Branches,
        }
    }
}

/// 지금 보여주는 diff
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffView {
    pub file: String,
    pub staged: bool,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone)]
pub struct DetailState {
    pub path: PathBuf,
    pub tab: DetailTab,
    pub focus: Panel,
    /// diff 를 보여줄 파일 목록 (마지막으로 포커스한 Unstaged/Staged)
    pub file_panel: Panel,
    pub unstaged_sel: usize,
    pub staged_sel: usize,
    pub branch_sel: usize,
    pub diff_scroll: usize,
    pub diff: Option<DiffView>,
    /// Commits 탭: 최근 커밋 (None = 아직 안 불러옴)
    pub history: Option<Vec<CommitInfo>>,
    pub commit_sel: usize,
    /// Stash 탭
    pub stashes: Option<Vec<StashItem>>,
    pub stash_sel: usize,
    /// 선택한 stash 의 diff (index, 줄)
    pub stash_diff: Option<(usize, Vec<DiffLine>)>,
    /// Worktrees 탭: 0 = 메인 작업 트리, 1.. = linked worktree
    pub worktree_sel: usize,
    history_pending: bool,
    stash_pending: bool,
    stash_diff_pending: Option<usize>,
}

/// stash 한 줄 (worker 가 git2 결과에서 옮겨 담는다)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashItem {
    pub index: usize,
    pub message: String,
    pub time: UnixTime,
}

/// Commits 탭에 보여줄 최근 커밋 수
pub const HISTORY_LIMIT: usize = 50;

/// worker 에 맡길 일. main 이 꺼내서 스레드로 실행하고 결과를 Action 으로 돌려준다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    /// collect + 상세 정보(줄 수·14일 활동) 계산
    LoadDetail(PathBuf),
    LoadDiff {
        repo: PathBuf,
        file: String,
        staged: bool,
    },
    ToggleStage {
        repo: PathBuf,
        file: String,
        staged: bool,
    },
    FetchAll(Vec<PathBuf>),
    Push {
        repo: PathBuf,
        branch: String,
        has_upstream: bool,
    },
    DeleteBranches {
        repo: PathBuf,
        names: Vec<String>,
    },
    Commit {
        repo: PathBuf,
        message: String,
    },
    LoadHistory(PathBuf),
    LoadStashes(PathBuf),
    LoadStashDiff {
        repo: PathBuf,
        index: usize,
    },
    /// 파일 감시로 바뀐 저장소 하나만 다시 읽기
    RefreshRepo(PathBuf),
    /// unstaged 변경 버리기 (휴지통으로 옮긴 뒤 index 에서 되살림)
    Discard {
        repo: PathBuf,
        file: String,
        untracked: bool,
    },
    /// `git pull --ff-only`
    Pull(PathBuf),
}

/// 파일 감시 중일 때 전체 재스캔 주기 하한 (새로 생긴·지운 저장소 찾기용)
pub const WATCH_RESCAN_SECS: u64 = 300;

/// TUI 밖에서 실행할 외부 도구
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalKind {
    Editor,
    Shell,
    Lazygit,
    Copy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct External {
    pub kind: ExternalKind,
    pub path: PathBuf,
    pub name: String,
}

/// 일괄 push·pull 팝업의 행 상태
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushState {
    Idle,
    Running,
    Done,
    Failed(String),
}

/// 화면 3 팝업 종류 — 같은 틀로 일괄 push 와 일괄 pull 을 그린다
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalKind {
    Push,
    Pull,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushRow {
    pub path: PathBuf,
    pub name: String,
    pub branch: String,
    /// `origin/main`, 새 브랜치면 None
    pub upstream: Option<String>,
    pub ahead: usize,
    /// pull 팝업: 원격에만 있는 커밋 수
    pub behind: usize,
    /// 커밋 안 한 변경이 있음 (push 되지 않고 남는다는 경고용)
    pub dirty: bool,
    pub checked: bool,
    pub state: PushState,
}

/// 화면 3 — 일괄 push(·pull) 확인
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushModal {
    pub kind: ModalKind,
    pub rows: Vec<PushRow>,
    pub sel: usize,
    /// push 를 시작했는지 (시작 후엔 선택 변경 불가)
    pub started: bool,
}

impl PushModal {
    pub fn checked_count(&self) -> usize {
        self.rows.iter().filter(|r| r.checked).count()
    }

    pub fn finished(&self) -> bool {
        self.started && !self.rows.iter().any(|r| r.state == PushState::Running)
    }
}

/// 확인 팝업. ⏎ 면 `job` 실행.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub title: String,
    pub lines: Vec<String>,
    /// 버튼 라벨, 예: `Stage`
    pub verb: String,
    /// 위험 작업이면 UNPUSHED 테두리
    pub danger: bool,
    pub job: Job,
}

/// Log 에 메모리로 유지하는 최대 개수 (SPEC 5장)
pub const LOG_CAPACITY: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    All,
    Dirty,
    Unpushed,
    Stale,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::All, Tab::Dirty, Tab::Unpushed, Tab::Stale];

    pub fn number(self) -> usize {
        self as usize + 1
    }

    pub fn name(self) -> &'static str {
        match self {
            Tab::All => "All",
            Tab::Dirty => "Dirty",
            Tab::Unpushed => "Unpushed",
            Tab::Stale => "Stale",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Activity,
    Status,
    Name,
}

impl Sort {
    pub fn next(self) -> Self {
        match self {
            Sort::Activity => Sort::Status,
            Sort::Status => Sort::Name,
            Sort::Name => Sort::Activity,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Sort::Activity => "last activity",
            Sort::Status => "status",
            Sort::Name => "name",
        }
    }
}

// Info·Error 는 2단계(스캔 완료·읽기 실패 로그)에서 쓰인다.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    Info,
    Success,
    Warning,
    Remote,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    /// `HH:MM:SS`
    pub time: String,
    pub repo: String,
    pub message: String,
    pub kind: LogKind,
}

#[derive(Debug)]
pub struct App {
    pub should_quit: bool,
    pub repos: Vec<RepoInfo>,
    /// 상대 시간 계산 기준. 데모·테스트에선 고정.
    pub now: UnixTime,
    pub stale_days: u32,
    /// 헤더에 보이는 루트 경로 (예: `~/dev`)
    pub root_label: String,
    pub last_scan: Option<UnixTime>,
    pub auto_fetch_minutes: u32,
    pub tab: Tab,
    pub sort: Sort,
    /// 확정된 이름 필터 (빈 문자열이면 없음)
    pub filter: String,
    /// `/` 입력 중인 필터. Some 이면 입력 모드.
    pub filter_input: Option<String>,
    /// 선택은 경로로 기억해서 탭·정렬이 바뀌어도 같은 저장소를 가리키게 한다.
    selected: Option<PathBuf>,
    pending_g: bool,
    /// 최신이 앞
    pub log: VecDeque<LogEntry>,
    /// 로컬 재스캔 주기 (0 = 끔)
    pub refresh_seconds: u64,
    /// Log 에 찍을 현재 시각 `HH:MM:SS`
    pub clock: String,
    /// 스캔 진행 중이면 (완료 수, 전체 수)
    pub scanning: Option<(usize, usize)>,
    /// main 이 확인해서 스캔 스레드를 띄운다
    pub scan_requested: bool,
    /// 이번 스캔 결과를 Log 에 남길지 (시작·`r` 만. 주기 재스캔은 조용히)
    scan_verbose: bool,
    scan_seen: HashSet<PathBuf>,
    pub screen: Screen,
    pub detail: Option<DetailState>,
    pub confirm: Option<Confirm>,
    /// main 이 꺼내 갈 일
    pub jobs: Vec<Job>,
    /// LoadDetail 이 진행 중인 저장소
    detail_pending: HashSet<PathBuf>,
    /// LoadDetail 이 실패한 저장소 (다음 스캔까지 다시 시도 안 함)
    detail_failed: HashSet<PathBuf>,
    /// 스캔으로 다시 읽혀서 상세 정보를 새로 계산해야 하는 저장소
    detail_stale: HashSet<PathBuf>,
    /// 요청해 둔 diff (repo, file, staged)
    diff_pending: Option<(PathBuf, String, bool)>,
    /// fetch all 진행 중이면 (완료 수, 전체 수)
    pub fetching: Option<(usize, usize)>,
    fetch_failed: usize,
    /// 마지막 fetch all 시작 시각 (자동 fetch 주기 계산)
    last_fetch: Option<UnixTime>,
    pub push_modal: Option<PushModal>,
    /// 스피너 프레임 (Tick 마다 하나씩)
    pub spinner: usize,
    /// `?` 도움말 팝업
    pub help: bool,
    /// main 이 실행할 외부 도구 요청
    pub external: Option<External>,
    /// `NO_COLOR` — 색을 끄고 기호만
    pub no_color: bool,
    /// `c` 커밋 메시지 입력 중
    pub commit_input: Option<String>,
    /// 파일 감시가 켜져 있으면 주기 재스캔은 새 저장소 찾기용으로만 (느리게)
    pub watching: bool,
    /// RefreshRepo 진행 중인 저장소
    refresh_pending: HashSet<PathBuf>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            should_quit: false,
            repos: Vec::new(),
            now: 0,
            stale_days: 21,
            root_label: String::new(),
            last_scan: None,
            auto_fetch_minutes: 0,
            tab: Tab::All,
            sort: Sort::Activity,
            filter: String::new(),
            filter_input: None,
            selected: None,
            pending_g: false,
            log: VecDeque::new(),
            refresh_seconds: 0,
            clock: String::new(),
            scanning: None,
            scan_requested: false,
            scan_verbose: false,
            scan_seen: HashSet::new(),
            screen: Screen::Dashboard,
            detail: None,
            confirm: None,
            jobs: Vec::new(),
            detail_pending: HashSet::new(),
            detail_failed: HashSet::new(),
            detail_stale: HashSet::new(),
            diff_pending: None,
            fetching: None,
            fetch_failed: 0,
            last_fetch: None,
            push_modal: None,
            spinner: 0,
            help: false,
            external: None,
            no_color: false,
            commit_input: None,
            watching: false,
            refresh_pending: HashSet::new(),
        }
    }
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_stale(&self, repo: &RepoInfo) -> bool {
        status::is_stale(repo, self.now, self.stale_days)
    }

    pub fn status_of(&self, repo: &RepoInfo) -> Status {
        status::status(repo, self.is_stale(repo))
    }

    fn in_tab(&self, repo: &RepoInfo, tab: Tab) -> bool {
        match tab {
            Tab::All => true,
            Tab::Dirty => status::in_dirty_tab(repo),
            Tab::Unpushed => status::in_unpushed_tab(repo),
            Tab::Stale => self.is_stale(repo),
        }
    }

    pub fn tab_count(&self, tab: Tab) -> usize {
        self.repos.iter().filter(|r| self.in_tab(r, tab)).count()
    }

    /// 지금 적용 중인 이름 필터 (입력 중이면 입력값)
    pub fn active_filter(&self) -> &str {
        self.filter_input.as_deref().unwrap_or(&self.filter)
    }

    /// 탭·필터·정렬을 적용한 표의 행 (repos 인덱스)
    pub fn visible(&self) -> Vec<usize> {
        let needle = self.active_filter().to_lowercase();
        let mut idx: Vec<usize> = (0..self.repos.len())
            .filter(|&i| {
                let r = &self.repos[i];
                self.in_tab(r, self.tab)
                    && (needle.is_empty() || r.name.to_lowercase().contains(&needle))
            })
            .collect();
        let by_activity = |a: &RepoInfo, b: &RepoInfo| {
            // 최근 것이 위, 시각 모르는 것은 맨 아래
            b.last_activity
                .unwrap_or(i64::MIN)
                .cmp(&a.last_activity.unwrap_or(i64::MIN))
        };
        idx.sort_by(|&a, &b| {
            let (ra, rb) = (&self.repos[a], &self.repos[b]);
            match self.sort {
                Sort::Activity => by_activity(ra, rb),
                Sort::Status => self
                    .status_of(ra)
                    .cmp(&self.status_of(rb))
                    .then_with(|| by_activity(ra, rb)),
                Sort::Name => ra.name.to_lowercase().cmp(&rb.name.to_lowercase()),
            }
            .then_with(|| ra.name.cmp(&rb.name))
        });
        idx
    }

    /// 표에서 선택된 행 번호 (visible 기준)
    pub fn selected_row(&self) -> Option<usize> {
        let visible = self.visible();
        if visible.is_empty() {
            return None;
        }
        let pos = self
            .selected
            .as_ref()
            .and_then(|p| visible.iter().position(|&i| &self.repos[i].path == p));
        Some(pos.unwrap_or(0))
    }

    pub fn selected_repo(&self) -> Option<&RepoInfo> {
        let visible = self.visible();
        self.selected_row().map(|row| &self.repos[visible[row]])
    }

    fn select_row(&mut self, row: usize) {
        let visible = self.visible();
        if let Some(&i) = visible.get(row) {
            self.selected = Some(self.repos[i].path.clone());
        }
    }

    pub fn push_log(&mut self, entry: LogEntry) {
        self.log.push_front(entry);
        self.log.truncate(LOG_CAPACITY);
    }

    fn request_scan(&mut self, verbose: bool) {
        if self.scanning.is_none() && !self.scan_requested {
            self.scan_requested = true;
            self.scan_verbose = verbose;
        }
    }

    fn log_now(&mut self, repo: &str, message: String, kind: LogKind) {
        let time = self.clock.clone();
        self.push_log(LogEntry {
            time,
            repo: repo.into(),
            message,
            kind,
        });
    }

    /// 키 해석 문맥
    pub fn key_context(&self) -> KeyContext {
        if self.help {
            KeyContext::Help
        } else if self.commit_input.is_some() {
            KeyContext::CommitInput
        } else if self.confirm.is_some() {
            KeyContext::Confirm
        } else if self.push_modal.is_some() {
            KeyContext::PushModal
        } else if self.filter_input.is_some() {
            KeyContext::Filter
        } else if self.screen == Screen::Detail {
            KeyContext::Detail
        } else {
            KeyContext::Dashboard
        }
    }

    /// `g` 를 한 번 누르고 다음 키를 기다리는 중 (main 이 시간 초과를 잰다)
    pub fn pending_g(&self) -> bool {
        self.pending_g
    }

    /// 외부 도구 대상: 상세 화면이면 그 저장소, 아니면 선택된 저장소.
    /// 상세 Worktrees 탭에서 linked worktree 를 골랐으면 그 worktree 폴더.
    fn request_external(&mut self, kind: ExternalKind) {
        if let Some(wt) = self.selected_worktree().cloned() {
            if wt.missing {
                let repo = self
                    .detail_repo()
                    .map(|r| r.name.clone())
                    .unwrap_or_default();
                let msg = format!("worktree {} folder is gone", display_path(&wt.path));
                self.log_now(&repo, msg, LogKind::Warning);
            } else {
                let name = wt
                    .path
                    .file_name()
                    .map_or_else(|| wt.name.clone(), |n| n.to_string_lossy().into_owned());
                self.external = Some(External {
                    kind,
                    path: wt.path,
                    name,
                });
            }
            return;
        }
        let repo = match self.screen {
            Screen::Detail => self.detail_repo(),
            Screen::Dashboard => self.selected_repo(),
        };
        if let Some(r) = repo {
            self.external = Some(External {
                kind,
                path: r.path.clone(),
                name: r.name.clone(),
            });
        }
    }

    /// 상세 Worktrees 탭에서 고른 linked worktree (메인 행이나 다른 탭이면 None)
    pub fn selected_worktree(&self) -> Option<&WorktreeInfo> {
        if self.screen != Screen::Detail {
            return None;
        }
        let d = self.detail.as_ref()?;
        if d.tab != DetailTab::Worktrees || d.worktree_sel == 0 {
            return None;
        }
        self.detail_repo()?.worktrees.get(d.worktree_sel - 1)
    }

    /// 상세 화면에 열린 저장소
    pub fn detail_repo(&self) -> Option<&RepoInfo> {
        let d = self.detail.as_ref()?;
        self.repos.iter().find(|r| r.path == d.path)
    }

    /// 상세 화면에서 diff 대상 파일: (파일, staged 여부)
    pub fn current_file(&self) -> Option<(&FileChange, bool)> {
        let d = self.detail.as_ref()?;
        let r = self.detail_repo()?;
        match d.file_panel {
            Panel::Staged => r.staged.get(d.staged_sel).map(|f| (f, true)),
            _ => r.unstaged.get(d.unstaged_sel).map(|f| (f, false)),
        }
    }

    /// 상세 정보를 계산할 저장소: 상세 화면이면 그 저장소, 대시보드면 선택된 저장소
    fn detail_target(&self) -> Option<PathBuf> {
        match self.screen {
            Screen::Detail => self.detail.as_ref().map(|d| d.path.clone()),
            Screen::Dashboard => self.selected_repo().map(|r| r.path.clone()),
        }
    }

    fn open_detail(&mut self) {
        let Some(r) = self.selected_repo() else {
            return;
        };
        let file_panel = if r.unstaged.is_empty() && !r.staged.is_empty() {
            Panel::Staged
        } else {
            Panel::Unstaged
        };
        self.detail = Some(DetailState {
            path: r.path.clone(),
            tab: DetailTab::Changes,
            focus: file_panel,
            file_panel,
            unstaged_sel: 0,
            staged_sel: 0,
            branch_sel: 0,
            diff_scroll: 0,
            diff: None,
            history: None,
            commit_sel: 0,
            stashes: None,
            stash_sel: 0,
            stash_diff: None,
            worktree_sel: 0,
            history_pending: false,
            stash_pending: false,
            stash_diff_pending: None,
        });
        self.screen = Screen::Detail;
    }

    /// 상세 화면의 선택 값을 목록 길이에 맞춘다.
    fn clamp_detail(&mut self) {
        let lens = self
            .detail_repo()
            .map(|r| (r.unstaged.len(), r.staged.len(), r.branches.len()));
        let wts = self.detail_repo().map_or(0, |r| r.worktrees.len());
        let (Some(d), Some((u, st, b))) = (self.detail.as_mut(), lens) else {
            return;
        };
        d.worktree_sel = d.worktree_sel.min(wts);
        d.unstaged_sel = d.unstaged_sel.min(u.saturating_sub(1));
        d.staged_sel = d.staged_sel.min(st.saturating_sub(1));
        d.branch_sel = d.branch_sel.min(b.saturating_sub(1));
        // 보던 목록이 비면 다른 목록으로
        if d.file_panel == Panel::Unstaged && u == 0 && st > 0 {
            d.file_panel = Panel::Staged;
        } else if d.file_panel == Panel::Staged && st == 0 && u > 0 {
            d.file_panel = Panel::Unstaged;
        }
    }

    /// 상세 화면에서 위아래 이동. `delta` 는 -1/+1, `to` 는 처음/끝으로 점프.
    fn move_detail(&mut self, delta: isize, to: Option<bool>) {
        let lens = self
            .detail_repo()
            .map(|r| (r.unstaged.len(), r.staged.len(), r.branches.len()));
        let diff_len = self
            .detail
            .as_ref()
            .and_then(|d| d.diff.as_ref())
            .map_or(0, |v| v.lines.len());
        let wt_len = self.detail_repo().map_or(0, |r| r.worktrees.len() + 1);
        let (Some(d), Some((u, st, b))) = (self.detail.as_mut(), lens) else {
            return;
        };
        let history_len = d.history.as_ref().map_or(0, Vec::len);
        let stash_len = d.stashes.as_ref().map_or(0, Vec::len);
        let (sel, len) = match (d.tab, d.focus) {
            (DetailTab::Branches, _) => (&mut d.branch_sel, b),
            (DetailTab::Commits, _) => (&mut d.commit_sel, history_len),
            (DetailTab::Stash, _) => (&mut d.stash_sel, stash_len),
            (DetailTab::Worktrees, _) => (&mut d.worktree_sel, wt_len),
            (DetailTab::Changes, Panel::Unstaged) => (&mut d.unstaged_sel, u),
            (DetailTab::Changes, Panel::Staged) => (&mut d.staged_sel, st),
            (DetailTab::Changes, Panel::Branches) => (&mut d.branch_sel, b),
            (DetailTab::Changes, Panel::Diff) => (&mut d.diff_scroll, diff_len),
        };
        let last = len.saturating_sub(1);
        *sel = match to {
            Some(true) => 0,
            Some(false) => last,
            None => sel.saturating_add_signed(delta).min(last),
        };
    }

    /// 선택한 파일 stage 토글 확인 팝업
    fn ask_toggle_stage(&mut self) {
        let Some(d) = &self.detail else { return };
        if !matches!(d.focus, Panel::Unstaged | Panel::Staged) {
            return;
        }
        let repo = d.path.clone();
        let Some((file, staged)) = self.current_file() else {
            return;
        };
        let (title, verb) = if staged {
            ("Unstage file", "Unstage")
        } else {
            ("Stage file", "Stage")
        };
        self.confirm = Some(Confirm {
            title: title.into(),
            lines: vec![file.path.clone()],
            verb: verb.into(),
            danger: false,
            job: Job::ToggleStage {
                repo,
                file: file.path.clone(),
                staged,
            },
        });
    }

    /// 상태를 보고 필요한 백그라운드 일을 큐에 넣는다 (update 끝에서 호출).
    fn ensure_jobs(&mut self) {
        if let Some(path) = self.detail_target() {
            let needs = self
                .repos
                .iter()
                .find(|r| r.path == path)
                .is_some_and(|r| r.error.is_none() && r.activity_14d.is_none())
                || self.detail_stale.contains(&path);
            if needs && !self.detail_pending.contains(&path) && !self.detail_failed.contains(&path)
            {
                self.detail_stale.remove(&path);
                self.detail_pending.insert(path.clone());
                self.jobs.push(Job::LoadDetail(path));
            }
        }

        if self.screen != Screen::Detail {
            return;
        }
        if let Some(d) = self.detail.as_mut() {
            match d.tab {
                DetailTab::Commits if d.history.is_none() && !d.history_pending => {
                    d.history_pending = true;
                    self.jobs.push(Job::LoadHistory(d.path.clone()));
                }
                DetailTab::Stash if d.stashes.is_none() && !d.stash_pending => {
                    d.stash_pending = true;
                    self.jobs.push(Job::LoadStashes(d.path.clone()));
                }
                DetailTab::Stash => {
                    let want = d
                        .stashes
                        .as_ref()
                        .and_then(|v| v.get(d.stash_sel))
                        .map(|e| e.index);
                    let shown = d.stash_diff.as_ref().map(|(i, _)| *i);
                    if let Some(index) = want {
                        if shown != Some(index) && d.stash_diff_pending != Some(index) {
                            d.stash_diff_pending = Some(index);
                            self.jobs.push(Job::LoadStashDiff {
                                repo: d.path.clone(),
                                index,
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        let want = self
            .current_file()
            .map(|(f, staged)| (f.path.clone(), staged));
        let Some(d) = self.detail.as_mut() else {
            return;
        };
        match want {
            None => d.diff = None,
            Some((file, staged)) => {
                let shown = d
                    .diff
                    .as_ref()
                    .is_some_and(|v| v.file == file && v.staged == staged);
                let key = (d.path.clone(), file.clone(), staged);
                if !shown && self.diff_pending.as_ref() != Some(&key) {
                    self.diff_pending = Some(key);
                    self.jobs.push(Job::LoadDiff {
                        repo: d.path.clone(),
                        file,
                        staged,
                    });
                }
            }
        }
    }

    /// 상태 변경은 이 함수 하나로만 한다.
    pub fn update(&mut self, action: Action) {
        self.apply(action);
        self.ensure_jobs();
    }

    fn apply(&mut self, action: Action) {
        let was_g = std::mem::take(&mut self.pending_g);
        if self.push_modal.is_some() && self.apply_modal(&action) {
            return;
        }
        if self.screen == Screen::Detail && self.apply_detail(&action, was_g) {
            return;
        }
        let len = self.visible().len();
        let row = self.selected_row().unwrap_or(0);
        match action {
            Action::Quit => self.should_quit = true,
            Action::MoveUp => self.select_row(row.saturating_sub(1)),
            Action::MoveDown => {
                if len > 0 {
                    self.select_row((row + 1).min(len - 1));
                }
            }
            Action::PressG => {
                if was_g {
                    self.select_row(0);
                } else {
                    self.pending_g = true;
                }
            }
            Action::MoveBottom => {
                if len > 0 {
                    self.select_row(len - 1);
                }
            }
            Action::SetTab(tab) => self.tab = tab,
            Action::CycleSort => self.sort = self.sort.next(),
            Action::StartFilter => self.filter_input = Some(self.filter.clone()),
            Action::FilterChar(c) => {
                if let Some(input) = &mut self.filter_input {
                    input.push(c);
                }
            }
            Action::FilterBackspace => {
                if let Some(input) = &mut self.filter_input {
                    input.pop();
                }
            }
            Action::FilterConfirm => {
                if let Some(input) = self.filter_input.take() {
                    self.filter = input.trim().to_string();
                }
            }
            Action::FilterCancel => self.filter_input = None,
            Action::ClearFilter => self.filter.clear(),
            Action::Rescan => self.request_scan(true),
            Action::Tick { now, clock } => {
                self.now = now;
                self.clock = clock;
                self.spinner = self.spinner.wrapping_add(1);
                if self.auto_fetch_minutes > 0 {
                    // 시작 직후엔 fetch 하지 않고 주기만큼 기다린다
                    let since = *self.last_fetch.get_or_insert(now);
                    if now - since >= i64::from(self.auto_fetch_minutes) * 60 {
                        self.start_fetch_all(false);
                    }
                }
                let interval = if self.watching {
                    self.refresh_seconds.max(WATCH_RESCAN_SECS)
                } else {
                    self.refresh_seconds
                };
                let due = self.last_scan.is_some_and(|t| now - t >= interval as i64);
                if self.refresh_seconds > 0 && due {
                    self.request_scan(false);
                }
            }
            Action::ScanLaunched => self.scan_requested = false,
            Action::ScanStarted { total } => {
                self.scanning = Some((0, total));
                self.scan_seen.clear();
            }
            Action::RepoScanned(info) => {
                if let Some((done, _)) = &mut self.scanning {
                    *done += 1;
                }
                if self.scan_verbose {
                    if let Some(err) = &info.error {
                        let first = err.lines().next().unwrap_or_default().to_string();
                        self.log_now(&info.name, first, LogKind::Error);
                    }
                }
                self.scan_seen.insert(info.path.clone());
                let mut info = *info;
                self.detail_failed.remove(&info.path);
                match self.repos.iter_mut().find(|r| r.path == info.path) {
                    Some(slot) => {
                        // 상세 정보는 비싸서 스캔이 안 채운다. 새로 계산될 때까지 이전 값을 유지.
                        if slot.activity_14d.is_some() {
                            carry_detail(slot, &mut info);
                            self.detail_stale.insert(info.path.clone());
                        }
                        *slot = info;
                    }
                    None => self.repos.push(info),
                }
            }
            Action::OpenDetail => self.open_detail(),
            Action::JobsTaken => self.jobs.clear(),
            Action::ConfirmYes => {
                if let Some(c) = self.confirm.take() {
                    self.jobs.push(c.job);
                }
            }
            Action::ConfirmNo => self.confirm = None,
            Action::DetailLoaded { path, result } => {
                self.detail_pending.remove(&path);
                match result {
                    Ok(info) => {
                        if let Some(slot) = self.repos.iter_mut().find(|r| r.path == path) {
                            *slot = *info;
                        }
                        // 파일 내용이 바뀌었을 수 있으니 diff 도 다시
                        if let Some(d) = self.detail.as_mut().filter(|d| d.path == path) {
                            if let Some(v) = &mut d.diff {
                                v.lines.clear();
                                v.file.clear();
                            }
                            // 열려 있는 탭 목록도 새로 (이전 목록은 새 결과가 올 때까지 보인다)
                            if d.history.is_some() && !d.history_pending {
                                d.history_pending = true;
                                self.jobs.push(Job::LoadHistory(path.clone()));
                            }
                            if d.stashes.is_some() && !d.stash_pending {
                                d.stash_pending = true;
                                self.jobs.push(Job::LoadStashes(path.clone()));
                            }
                        }
                        self.clamp_detail();
                    }
                    Err(e) => {
                        self.detail_failed.insert(path.clone());
                        let name = repo_name(&path);
                        self.log_now(&name, e, LogKind::Error);
                    }
                }
            }
            Action::DiffLoaded {
                repo,
                file,
                staged,
                result,
            } => {
                if self.diff_pending.as_ref() != Some(&(repo.clone(), file.clone(), staged)) {
                    return;
                }
                self.diff_pending = None;
                let lines = result.unwrap_or_else(|e| {
                    vec![DiffLine {
                        kind: DiffLineKind::Meta,
                        old_no: None,
                        new_no: None,
                        text: e,
                    }]
                });
                if let Some(d) = self.detail.as_mut().filter(|d| d.path == repo) {
                    let same_file = d.diff.as_ref().is_some_and(|v| v.file == file);
                    if !same_file {
                        d.diff_scroll = 0;
                    }
                    d.diff = Some(DiffView {
                        file,
                        staged,
                        lines,
                    });
                }
            }
            Action::JobFailed { repo, message } => {
                let name = repo_name(&repo);
                self.log_now(&name, message, LogKind::Error);
            }
            Action::FetchAll => self.start_fetch_all(true),
            Action::OpenEditor => self.request_external(ExternalKind::Editor),
            Action::OpenShell => self.request_external(ExternalKind::Shell),
            Action::OpenLazygit => self.request_external(ExternalKind::Lazygit),
            Action::CopyPath => self.request_external(ExternalKind::Copy),
            Action::GTimeout => {
                // 아래 was_g 는 이미 꺼냈으므로 여기 도착했다면 g 한 번만 눌린 상태였다
                if was_g {
                    self.request_external(ExternalKind::Lazygit);
                }
            }
            Action::CommitChar(c) => {
                if let Some(m) = &mut self.commit_input {
                    m.push(c);
                }
            }
            Action::CommitBackspace => {
                if let Some(m) = &mut self.commit_input {
                    m.pop();
                }
            }
            Action::CommitCancel => self.commit_input = None,
            Action::CommitSubmit => self.submit_commit(),
            Action::CommitDone { repo, result, info } => {
                let name = info.name.clone();
                match result {
                    Ok(msg) => self.log_now(&name, msg, LogKind::Success),
                    Err(e) => self.log_now(&name, format!("commit failed: {e}"), LogKind::Error),
                }
                if info.error.is_none() {
                    self.replace_repo(*info);
                    self.clamp_detail();
                }
                if let Some(d) = self.detail.as_mut().filter(|d| d.path == repo) {
                    // 새 커밋이 생겼으니 이력 다시
                    d.history = None;
                    d.history_pending = false;
                }
            }
            Action::HistoryLoaded { repo, result } => {
                if let Some(d) = self.detail.as_mut().filter(|d| d.path == repo) {
                    d.history_pending = false;
                    match result {
                        Ok(v) => {
                            d.commit_sel = d.commit_sel.min(v.len().saturating_sub(1));
                            d.history = Some(v);
                        }
                        Err(e) => {
                            d.history = Some(Vec::new());
                            let name = repo_name(&repo);
                            self.log_now(&name, e, LogKind::Error);
                        }
                    }
                }
            }
            Action::StashesLoaded { repo, result } => {
                if let Some(d) = self.detail.as_mut().filter(|d| d.path == repo) {
                    d.stash_pending = false;
                    match result {
                        Ok(v) => {
                            d.stash_sel = d.stash_sel.min(v.len().saturating_sub(1));
                            // 목록이 바뀌면 diff 도 다시 (index 가 밀릴 수 있다)
                            if d.stashes.as_ref() != Some(&v) {
                                d.stash_diff = None;
                            }
                            d.stashes = Some(v);
                        }
                        Err(e) => {
                            d.stashes = Some(Vec::new());
                            let name = repo_name(&repo);
                            self.log_now(&name, e, LogKind::Error);
                        }
                    }
                }
            }
            Action::StashDiffLoaded {
                repo,
                index,
                result,
            } => {
                if let Some(d) = self.detail.as_mut().filter(|d| d.path == repo) {
                    if d.stash_diff_pending == Some(index) {
                        d.stash_diff_pending = None;
                        let lines = result.unwrap_or_else(|e| {
                            vec![DiffLine {
                                kind: DiffLineKind::Meta,
                                old_no: None,
                                new_no: None,
                                text: e,
                            }]
                        });
                        d.stash_diff = Some((index, lines));
                    }
                }
            }
            Action::ViewStash => {
                self.open_detail();
                if let Some(d) = self.detail.as_mut() {
                    d.tab = DetailTab::Stash;
                }
            }
            Action::RepoChanged(path) => {
                // 전체 스캔 중이면 그 결과가 곧 온다
                let known = self.repos.iter().any(|r| r.path == path);
                if known && self.scanning.is_none() && self.refresh_pending.insert(path.clone()) {
                    self.jobs.push(Job::RefreshRepo(path));
                }
            }
            Action::RepoRefreshed(info) => {
                self.refresh_pending.remove(&info.path);
                if self.repos.iter().any(|r| r.path == info.path) {
                    let path = info.path.clone();
                    self.replace_repo(*info);
                    // 상세 정보(줄 수·diff)도 새로
                    if self.detail_target().as_ref() == Some(&path) {
                        self.detail_stale.insert(path);
                    }
                    self.clamp_detail();
                }
            }
            Action::ShowHelp => self.help = true,
            Action::CloseHelp => self.help = false,
            Action::ExternalTaken => self.external = None,
            Action::ExternalDone { repo, result } => match result {
                Ok(msg) => self.log_now(&repo, msg, LogKind::Success),
                Err(e) => self.log_now(&repo, e, LogKind::Error),
            },
            Action::OpenPushModal => self.open_push_modal(),
            Action::OpenPullModal => self.open_pull_modal(),
            Action::DiscardDone { repo, file, result } => {
                let name = repo_name(&repo);
                match result {
                    Ok(()) => self.log_now(
                        &name,
                        format!("discarded {file} (moved to Trash)"),
                        LogKind::Success,
                    ),
                    Err(e) => self.log_now(&name, format!("discard failed: {e}"), LogKind::Error),
                }
            }
            Action::PullDone { repo, result, info } => {
                let name = info.name.clone();
                let before = self
                    .repos
                    .iter()
                    .find(|r| r.path == repo)
                    .map_or(0, |r| r.behind);
                let state = match &result {
                    Ok(()) => {
                        let up = info.upstream.clone().unwrap_or_else(|| "upstream".into());
                        let n = before.saturating_sub(info.behind);
                        let msg = if n == 0 {
                            format!("pulled from {up}")
                        } else {
                            let s = if n == 1 { "" } else { "s" };
                            format!("pulled {n} commit{s} from {up}")
                        };
                        self.log_now(&name, msg, LogKind::Success);
                        PushState::Done
                    }
                    Err(e) => {
                        self.log_now(&name, format!("pull failed: {e}"), LogKind::Error);
                        PushState::Failed(e.clone())
                    }
                };
                if let Some(m) = &mut self.push_modal {
                    if let Some(row) = m.rows.iter_mut().find(|r| r.path == repo) {
                        row.state = state;
                    }
                }
                if info.error.is_none() {
                    self.replace_repo(*info);
                    self.clamp_detail();
                }
            }
            Action::FetchDone { path, result, info } => {
                if let Some((done, _)) = &mut self.fetching {
                    *done += 1;
                }
                let name = info.name.clone();
                match result {
                    Err(e) => {
                        self.fetch_failed += 1;
                        self.log_now(&name, e, LogKind::Error);
                    }
                    Ok(()) => {
                        let before = self
                            .repos
                            .iter()
                            .find(|r| r.path == path)
                            .map_or(0, |r| r.behind);
                        if info.behind > before {
                            let up = info.upstream.clone().unwrap_or_else(|| "remote".into());
                            let n = info.behind - before;
                            let s = if n == 1 { "" } else { "s" };
                            self.log_now(
                                &name,
                                format!("{n} new commit{s} on {up}"),
                                LogKind::Remote,
                            );
                        }
                    }
                }
                self.replace_repo(*info);
            }
            Action::FetchAllDone { millis } => {
                let total = self.fetching.take().map_or(0, |(_, t)| t);
                let failed = std::mem::take(&mut self.fetch_failed);
                let secs = millis as f64 / 1000.0;
                if failed == 0 {
                    self.log_now(
                        "fetch",
                        format!("{total} repos ok ({secs:.1}s)"),
                        LogKind::Success,
                    );
                } else {
                    let ok = total - failed;
                    self.log_now(
                        "fetch",
                        format!("{ok} ok, {failed} failed ({secs:.1}s)"),
                        LogKind::Warning,
                    );
                }
            }
            Action::PushDone {
                repo,
                branch,
                result,
                info,
            } => {
                let name = info.name.clone();
                let target = info
                    .upstream
                    .clone()
                    .unwrap_or_else(|| format!("origin/{branch}"));
                let state = match &result {
                    Ok(()) => {
                        self.log_now(
                            &name,
                            format!("pushed {branch} → {target}"),
                            LogKind::Success,
                        );
                        PushState::Done
                    }
                    Err(e) => {
                        self.log_now(&name, format!("push failed: {e}"), LogKind::Error);
                        PushState::Failed(e.clone())
                    }
                };
                if let Some(m) = &mut self.push_modal {
                    if let Some(row) = m.rows.iter_mut().find(|r| r.path == repo) {
                        row.state = state;
                    }
                }
                if info.error.is_none() {
                    self.replace_repo(*info);
                    self.clamp_detail();
                }
            }
            Action::BranchesDeleted {
                repo: _,
                results,
                info,
            } => {
                let name = info.name.clone();
                let deleted: Vec<&str> = results
                    .iter()
                    .filter(|(_, r)| r.is_ok())
                    .map(|(b, _)| b.as_str())
                    .collect();
                if !deleted.is_empty() {
                    self.log_now(
                        &name,
                        format!("deleted {}", deleted.join(", ")),
                        LogKind::Success,
                    );
                }
                for (b, r) in &results {
                    if let Err(e) = r {
                        self.log_now(&name, format!("{b}: {e}"), LogKind::Error);
                    }
                }
                if info.error.is_none() {
                    self.replace_repo(*info);
                    self.clamp_detail();
                }
            }
            // 팝업·상세 화면 전용 키는 여기서 무시
            Action::ModalToggle
            | Action::ModalSelectAll
            | Action::ModalSubmit
            | Action::ModalClose
            | Action::AskPush
            | Action::AskDeleteMerged
            | Action::AskDiscard
            | Action::StartCommit => {}
            Action::Back
            | Action::NextPanel
            | Action::PrevPanel
            | Action::SetDetailTab(_)
            | Action::ScrollDiff(_)
            | Action::ToggleStage => {}
            Action::ScanFinished { millis } => {
                self.scanning = None;
                let seen = std::mem::take(&mut self.scan_seen);
                self.repos.retain(|r| seen.contains(&r.path));
                self.last_scan = Some(self.now);
                if std::mem::take(&mut self.scan_verbose) {
                    let msg = format!(
                        "{} repos ({:.1}s)",
                        self.repos.len(),
                        millis as f64 / 1000.0
                    );
                    self.log_now("scan", msg, LogKind::Success);
                }
            }
        }
    }
}

impl App {
    /// 상세 화면에서 처리한 Action 이면 true. 나머지(Quit, 백그라운드 결과 등)는 공통 처리로.
    fn apply_detail(&mut self, action: &Action, was_g: bool) -> bool {
        match action {
            Action::Back | Action::ClearFilter => {
                self.screen = Screen::Dashboard;
                self.detail = None;
                self.diff_pending = None;
            }
            Action::MoveUp => self.move_detail(-1, None),
            Action::MoveDown => self.move_detail(1, None),
            Action::PressG => {
                if was_g {
                    self.move_detail(0, Some(true));
                } else {
                    self.pending_g = true;
                }
            }
            Action::MoveBottom => self.move_detail(0, Some(false)),
            Action::ScrollDiff(n) => {
                let len = self
                    .detail
                    .as_ref()
                    .and_then(|d| d.diff.as_ref())
                    .map_or(0, |v| v.lines.len());
                if let Some(d) = self.detail.as_mut() {
                    d.diff_scroll = d
                        .diff_scroll
                        .saturating_add_signed(*n as isize)
                        .min(len.saturating_sub(1));
                }
            }
            Action::NextPanel | Action::PrevPanel => {
                if let Some(d) = self.detail.as_mut() {
                    d.focus = if *action == Action::NextPanel {
                        d.focus.next()
                    } else {
                        d.focus.prev()
                    };
                    if matches!(d.focus, Panel::Unstaged | Panel::Staged) {
                        d.file_panel = d.focus;
                    }
                }
            }
            Action::SetDetailTab(tab) => {
                if let Some(d) = self.detail.as_mut() {
                    d.tab = *tab;
                }
            }
            Action::ToggleStage => self.ask_toggle_stage(),
            Action::AskPush => self.ask_push(),
            Action::AskDeleteMerged => self.ask_delete_merged(),
            Action::AskDiscard => self.ask_discard(),
            Action::StartCommit => self.start_commit(),
            _ => return false,
        }
        true
    }
}

impl App {
    /// 스캔이 아닌 경로(fetch·push 뒤)로 다시 읽은 행을 넣는다.
    fn replace_repo(&mut self, mut info: RepoInfo) {
        match self.repos.iter_mut().find(|r| r.path == info.path) {
            Some(slot) => {
                if info.activity_14d.is_none() && slot.activity_14d.is_some() {
                    carry_detail(slot, &mut info);
                    self.detail_stale.insert(info.path.clone());
                }
                *slot = info;
            }
            None => self.repos.push(info),
        }
    }

    fn start_fetch_all(&mut self, manual: bool) {
        if self.fetching.is_some() {
            return;
        }
        let paths: Vec<PathBuf> = self
            .repos
            .iter()
            .filter(|r| r.error.is_none() && r.has_remote)
            .map(|r| r.path.clone())
            .collect();
        self.last_fetch = Some(self.now);
        if paths.is_empty() {
            if manual {
                self.log_now(
                    "fetch",
                    "no repositories with a remote".into(),
                    LogKind::Info,
                );
            }
            return;
        }
        self.fetching = Some((0, paths.len()));
        self.fetch_failed = 0;
        self.jobs.push(Job::FetchAll(paths));
    }

    fn start_commit(&mut self) {
        let Some(r) = self.detail_repo() else { return };
        if r.staged.is_empty() {
            let name = r.name.clone();
            self.log_now(
                &name,
                "nothing staged — press space on a file to stage it".into(),
                LogKind::Info,
            );
            return;
        }
        self.commit_input = Some(String::new());
    }

    /// 커밋 메시지 확정: 입력 자체가 확인 단계다 (빈 메시지는 무시).
    fn submit_commit(&mut self) {
        let Some(message) = self.commit_input.take() else {
            return;
        };
        let message = message.trim().to_string();
        let Some(repo) = self.detail.as_ref().map(|d| d.path.clone()) else {
            return;
        };
        if message.is_empty() {
            // 입력창은 그대로 둔다
            self.commit_input = Some(String::new());
            return;
        }
        self.jobs.push(Job::Commit { repo, message });
    }

    fn ask_push(&mut self) {
        let Some(r) = self.detail_repo() else { return };
        let name = r.name.clone();
        let problem = if !r.has_remote {
            Some("no remote to push to")
        } else if r.detached {
            Some("detached HEAD — check out a branch to push")
        } else if r.upstream.is_some() && r.ahead == 0 {
            Some("nothing to push")
        } else {
            None
        };
        if let Some(msg) = problem {
            self.log_now(&name, msg.into(), LogKind::Info);
            return;
        }
        let r = self.detail_repo().expect("checked above");
        let mut lines = match &r.upstream {
            Some(up) => vec![format!(
                "{}  →  {up}    ↑{} commit{}",
                r.branch,
                r.ahead,
                if r.ahead == 1 { "" } else { "s" }
            )],
            None => vec![
                format!("{}  →  origin/{}  (new branch)", r.branch, r.branch),
                format!("Runs git push -u origin {}", r.branch),
            ],
        };
        if r.modified + r.untracked > 0 {
            lines.push("Uncommitted changes stay local — only commits are pushed.".into());
        }
        self.confirm = Some(Confirm {
            title: format!("Push {name}"),
            lines,
            verb: "Push".into(),
            danger: true,
            job: Job::Push {
                repo: r.path.clone(),
                branch: r.branch.clone(),
                has_upstream: r.upstream.is_some(),
            },
        });
    }

    fn ask_delete_merged(&mut self) {
        let Some(r) = self.detail_repo() else { return };
        let names = crate::git_cli::deletable_branches(r);
        let (path, name) = (r.path.clone(), r.name.clone());
        if names.is_empty() {
            self.log_now(&name, "no merged branches to delete".into(), LogKind::Info);
            return;
        }
        let mut lines: Vec<String> = names.iter().map(|n| format!("  {n}")).collect();
        lines.push(String::new());
        lines.push("Runs git branch -d (git refuses unmerged branches).".into());
        let n = names.len();
        self.confirm = Some(Confirm {
            title: "Delete merged branches".into(),
            lines,
            verb: format!("Delete {n}"),
            danger: true,
            job: Job::DeleteBranches { repo: path, names },
        });
    }

    fn open_push_modal(&mut self) {
        let mut candidates: Vec<&RepoInfo> = self
            .repos
            .iter()
            .filter(|r| r.error.is_none() && !r.detached && r.has_remote)
            .filter(|r| r.ahead > 0 || r.upstream.is_none())
            .collect();
        // 기본 선택(upstream 있음) 먼저, 그 안에선 최근 활동 순 (DESIGN 5장 예시 순서)
        candidates.sort_by_key(|r| (r.upstream.is_none(), std::cmp::Reverse(r.last_activity)));
        let rows: Vec<PushRow> = candidates
            .into_iter()
            .map(|r| PushRow {
                path: r.path.clone(),
                name: r.name.clone(),
                branch: r.branch.clone(),
                upstream: r.upstream.clone(),
                ahead: r.ahead,
                behind: r.behind,
                dirty: r.modified + r.untracked + r.conflicted > 0,
                // upstream 있는 것만 기본 선택 (SPEC 5장)
                checked: r.upstream.is_some(),
                state: PushState::Idle,
            })
            .collect();
        if rows.is_empty() {
            self.log_now("push", "nothing to push".into(), LogKind::Info);
            return;
        }
        self.push_modal = Some(PushModal {
            kind: ModalKind::Push,
            rows,
            sel: 0,
            started: false,
        });
    }

    /// `F` 일괄 pull 팝업 (SPEC 5장). 대상: upstream 있고 behind > 0 (마지막 fetch 기준).
    fn open_pull_modal(&mut self) {
        let mut candidates: Vec<&RepoInfo> = self
            .repos
            .iter()
            .filter(|r| r.error.is_none() && !r.detached && r.upstream.is_some() && r.behind > 0)
            .collect();
        // fast-forward 되는 것 먼저, 그 안에선 최근 활동 순
        candidates.sort_by_key(|r| (r.ahead > 0, std::cmp::Reverse(r.last_activity)));
        let rows: Vec<PushRow> = candidates
            .into_iter()
            .map(|r| PushRow {
                path: r.path.clone(),
                name: r.name.clone(),
                branch: r.branch.clone(),
                upstream: r.upstream.clone(),
                ahead: r.ahead,
                behind: r.behind,
                dirty: r.modified + r.untracked + r.conflicted > 0,
                // 갈라진 저장소는 --ff-only 로 안 되니 기본 해제
                checked: r.ahead == 0,
                state: PushState::Idle,
            })
            .collect();
        if rows.is_empty() {
            self.log_now(
                "pull",
                "nothing to pull — press f to fetch first".into(),
                LogKind::Info,
            );
            return;
        }
        self.push_modal = Some(PushModal {
            kind: ModalKind::Pull,
            rows,
            sel: 0,
            started: false,
        });
    }

    /// `x` 선택한 unstaged 파일 변경 버리기 확인 팝업 (Unstaged 패널에서만)
    fn ask_discard(&mut self) {
        let Some(d) = &self.detail else { return };
        if d.tab != DetailTab::Changes || d.focus != Panel::Unstaged {
            return;
        }
        let repo = d.path.clone();
        let Some((file, false)) = self.current_file() else {
            return;
        };
        let r = self.detail_repo().expect("current_file implies repo");
        let name = r.name.clone();
        if file.code == "U" {
            let msg = format!("{} has conflicts — resolve them in lazygit", file.path);
            self.log_now(&name, msg, LogKind::Info);
            return;
        }
        let untracked = file.code == "??";
        let has_staged = r.staged.iter().any(|s| s.path == file.path);
        let mut lines = vec![if untracked {
            format!("{}   untracked — it will be removed", file.path)
        } else {
            match (file.additions, file.deletions) {
                (Some(a), Some(d)) => format!("{}   +{a} −{d} will be discarded", file.path),
                _ => format!("{}   changes will be discarded", file.path),
            }
        }];
        lines.push("The current file goes to the Trash — restore it from there.".into());
        if has_staged {
            lines.push("Staged changes are kept.".into());
        }
        self.confirm = Some(Confirm {
            title: "Discard changes".into(),
            lines,
            verb: "Discard".into(),
            danger: true,
            job: Job::Discard {
                repo,
                file: file.path.clone(),
                untracked,
            },
        });
    }

    /// 일괄 push 팝업이 처리한 Action 이면 true
    fn apply_modal(&mut self, action: &Action) -> bool {
        let Some(m) = self.push_modal.as_mut() else {
            return false;
        };
        match action {
            Action::MoveUp => m.sel = m.sel.saturating_sub(1),
            Action::MoveDown => m.sel = (m.sel + 1).min(m.rows.len().saturating_sub(1)),
            Action::ModalToggle if !m.started => {
                if let Some(r) = m.rows.get_mut(m.sel) {
                    r.checked = !r.checked;
                }
            }
            Action::ModalSelectAll if !m.started => {
                let all = m.rows.iter().all(|r| r.checked);
                for r in &mut m.rows {
                    r.checked = !all;
                }
            }
            Action::ModalSubmit => {
                if m.finished() {
                    self.push_modal = None;
                } else if !m.started && m.checked_count() > 0 {
                    m.started = true;
                    for r in m.rows.iter_mut().filter(|r| r.checked) {
                        r.state = PushState::Running;
                        self.jobs.push(match m.kind {
                            ModalKind::Push => Job::Push {
                                repo: r.path.clone(),
                                branch: r.branch.clone(),
                                has_upstream: r.upstream.is_some(),
                            },
                            ModalKind::Pull => Job::Pull(r.path.clone()),
                        });
                    }
                }
            }
            // 진행 중에 닫아도 push 는 계속되고 결과는 Log 에 남는다
            Action::ModalClose => self.push_modal = None,
            Action::ModalToggle | Action::ModalSelectAll => {}
            _ => return false,
        }
        true
    }
}

fn repo_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// 스캔이 안 채우는 상세 필드(줄 수·14일 활동)를 이전 값에서 옮긴다.
fn carry_detail(old: &RepoInfo, new: &mut RepoInfo) {
    new.activity_14d = old.activity_14d.clone();
    let carry = |old_list: &[FileChange], new_list: &mut [FileChange]| {
        for f in new_list {
            if let Some(o) = old_list
                .iter()
                .find(|o| o.path == f.path && o.code == f.code)
            {
                f.additions = o.additions;
                f.deletions = o.deletions;
            }
        }
    };
    carry(&old.staged, &mut new.staged);
    carry(&old.unstaged, &mut new.unstaged);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;

    fn names(app: &App) -> Vec<String> {
        app.visible()
            .into_iter()
            .map(|i| app.repos[i].name.clone())
            .collect()
    }

    #[test]
    fn quit_sets_flag() {
        let mut app = App::new();
        app.update(Action::Quit);
        assert!(app.should_quit);
    }

    #[test]
    fn demo_tab_counts() {
        let app = demo::app();
        assert_eq!(app.tab_count(Tab::All), 14);
        assert_eq!(app.tab_count(Tab::Dirty), 5);
        assert_eq!(app.tab_count(Tab::Unpushed), 4);
        assert_eq!(app.tab_count(Tab::Stale), 4);
    }

    #[test]
    fn default_sort_is_recent_first() {
        let app = demo::app();
        let n = names(&app);
        assert_eq!(n.first().unwrap(), "keybar");
        assert_eq!(n.last().unwrap(), "dotfiles");
    }

    #[test]
    fn sort_cycles_status_then_name() {
        let mut app = demo::app();
        app.update(Action::CycleSort);
        assert_eq!(app.sort, Sort::Status);
        let n = names(&app);
        // dirty 5개가 먼저, 그 안에서는 최근 순
        assert_eq!(&n[..2], ["keybar", "trikey"]);
        assert_eq!(n[4], "desktop-cat");
        app.update(Action::CycleSort);
        assert_eq!(names(&app)[0], "daily-chinese");
        app.update(Action::CycleSort);
        assert_eq!(app.sort, Sort::Activity);
    }

    #[test]
    fn movement_and_bounds() {
        let mut app = demo::app();
        assert_eq!(app.selected_row(), Some(0));
        app.update(Action::MoveUp);
        assert_eq!(app.selected_row(), Some(0));
        app.update(Action::MoveDown);
        app.update(Action::MoveDown);
        assert_eq!(app.selected_repo().unwrap().name, "daily-chinese");
        app.update(Action::MoveBottom);
        assert_eq!(app.selected_row(), Some(13));
        app.update(Action::MoveDown);
        assert_eq!(app.selected_row(), Some(13));
        app.update(Action::PressG);
        assert_eq!(app.selected_row(), Some(13));
        app.update(Action::PressG);
        assert_eq!(app.selected_row(), Some(0));
    }

    #[test]
    fn g_then_other_key_does_not_jump() {
        let mut app = demo::app();
        app.update(Action::MoveBottom);
        app.update(Action::PressG);
        app.update(Action::MoveUp);
        app.update(Action::PressG);
        assert_eq!(app.selected_row(), Some(12));
    }

    #[test]
    fn selection_follows_repo_across_tabs() {
        let mut app = demo::app();
        app.update(Action::MoveDown); // trikey
        app.update(Action::SetTab(Tab::Unpushed));
        assert_eq!(app.selected_repo().unwrap().name, "trikey");
        app.update(Action::SetTab(Tab::Stale)); // trikey 없음 → 첫 행
        assert_eq!(app.selected_row(), Some(0));
    }

    #[test]
    fn filter_typing_confirm_cancel() {
        let mut app = demo::app();
        app.update(Action::StartFilter);
        for c in "CHIN".chars() {
            app.update(Action::FilterChar(c));
        }
        assert_eq!(names(&app), ["daily-chinese"]);
        app.update(Action::FilterConfirm);
        assert_eq!(app.filter, "CHIN");
        assert!(app.filter_input.is_none());
        assert_eq!(names(&app), ["daily-chinese"]);

        app.update(Action::StartFilter);
        app.update(Action::FilterBackspace);
        app.update(Action::FilterBackspace);
        app.update(Action::FilterBackspace);
        app.update(Action::FilterBackspace);
        app.update(Action::FilterChar('z'));
        app.update(Action::FilterChar('z'));
        assert!(names(&app).is_empty());
        app.update(Action::FilterCancel);
        assert_eq!(names(&app), ["daily-chinese"]);

        app.update(Action::ClearFilter);
        assert_eq!(names(&app).len(), 14);
    }

    #[test]
    fn log_keeps_last_50() {
        let mut app = App::new();
        for i in 0..60 {
            app.push_log(LogEntry {
                time: "00:00:00".into(),
                repo: format!("r{i}"),
                message: String::new(),
                kind: LogKind::Info,
            });
        }
        assert_eq!(app.log.len(), LOG_CAPACITY);
        assert_eq!(app.log[0].repo, "r59");
    }

    fn repo_at(path: &str) -> Box<RepoInfo> {
        Box::new(RepoInfo {
            name: path.trim_start_matches('/').into(),
            path: path.into(),
            ..Default::default()
        })
    }

    #[test]
    fn scan_fills_progressively_and_drops_vanished_repos() {
        let mut app = App::new();
        app.repos.push(*repo_at("/gone"));
        app.update(Action::Rescan);
        assert!(app.scan_requested);
        app.update(Action::ScanLaunched);
        assert!(!app.scan_requested);
        app.update(Action::ScanStarted { total: 2 });
        app.update(Action::RepoScanned(repo_at("/a")));
        assert_eq!(app.scanning, Some((1, 2)));
        // 진행 중에도 행이 바로 보인다
        assert_eq!(app.repos.len(), 2);
        // 진행 중 재요청은 무시
        app.update(Action::Rescan);
        assert!(!app.scan_requested);
        let mut broken = repo_at("/b");
        broken.error = Some("bad object\nmore".into());
        app.update(Action::RepoScanned(broken));
        app.update(Action::ScanFinished { millis: 400 });
        assert_eq!(app.scanning, None);
        let names: Vec<_> = app.repos.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
        assert_eq!(app.log[0].message, "2 repos (0.4s)");
        assert_eq!(app.log[1].message, "bad object");
        assert_eq!(app.log[1].kind, LogKind::Error);
    }

    #[test]
    fn rescan_replaces_existing_row() {
        let mut app = App::new();
        app.update(Action::ScanStarted { total: 1 });
        app.update(Action::RepoScanned(repo_at("/a")));
        app.update(Action::ScanFinished { millis: 1 });
        let mut changed = repo_at("/a");
        changed.modified = 3;
        app.update(Action::ScanStarted { total: 1 });
        app.update(Action::RepoScanned(changed));
        app.update(Action::ScanFinished { millis: 1 });
        assert_eq!(app.repos.len(), 1);
        assert_eq!(app.repos[0].modified, 3);
    }

    #[test]
    fn periodic_rescan_is_quiet_and_respects_interval() {
        let mut app = App::new();
        app.refresh_seconds = 10;
        let tick = |now| Action::Tick {
            now,
            clock: "12:00:00".into(),
        };
        app.update(tick(100));
        assert!(!app.scan_requested, "no first scan yet → periodic waits");
        app.update(Action::ScanStarted { total: 0 });
        app.update(Action::ScanFinished { millis: 1 });
        app.update(tick(105));
        assert!(!app.scan_requested);
        app.update(tick(110));
        assert!(app.scan_requested);
        app.update(Action::ScanLaunched);
        app.update(Action::ScanStarted { total: 0 });
        app.update(Action::ScanFinished { millis: 1 });
        assert!(app.log.is_empty(), "periodic scans are not logged");
    }

    fn ok_info(path: &str, behind: usize) -> Box<RepoInfo> {
        let mut r = repo_at(path);
        r.has_remote = true;
        r.upstream = Some("origin/main".into());
        r.behind = behind;
        r
    }

    #[test]
    fn fetch_all_logs_new_commits_and_summary() {
        let mut app = App::new();
        app.clock = "12:00:00".into();
        app.repos = vec![*ok_info("/a", 0), *ok_info("/b", 0)];
        app.update(Action::FetchAll);
        assert_eq!(app.fetching, Some((0, 2)));
        let fetches = |app: &App| {
            app.jobs
                .iter()
                .filter(|j| matches!(j, Job::FetchAll(p) if p.len() == 2))
                .count()
        };
        assert_eq!(fetches(&app), 1);
        app.update(Action::FetchAll); // 진행 중 재요청 무시
        assert_eq!(fetches(&app), 1);
        app.update(Action::FetchDone {
            path: "/a".into(),
            result: Ok(()),
            info: ok_info("/a", 3),
        });
        app.update(Action::FetchDone {
            path: "/b".into(),
            result: Err("could not read from remote".into()),
            info: ok_info("/b", 0),
        });
        app.update(Action::FetchAllDone { millis: 1800 });
        assert_eq!(app.fetching, None);
        assert_eq!(app.repos[0].behind, 3);
        let msgs: Vec<_> = app
            .log
            .iter()
            .map(|e| (e.message.as_str(), e.kind))
            .collect();
        assert_eq!(
            msgs,
            [
                ("1 ok, 1 failed (1.8s)", LogKind::Warning),
                ("could not read from remote", LogKind::Error),
                ("3 new commits on origin/main", LogKind::Remote),
            ]
        );
    }

    #[test]
    fn auto_fetch_waits_one_interval() {
        let mut app = App::new();
        app.auto_fetch_minutes = 5;
        app.repos = vec![*ok_info("/a", 0)];
        let tick = |now| Action::Tick {
            now,
            clock: String::new(),
        };
        app.update(tick(1000));
        assert!(app.fetching.is_none());
        app.update(tick(1000 + 299));
        assert!(app.fetching.is_none());
        app.update(tick(1000 + 300));
        assert!(app.fetching.is_some());
    }

    #[test]
    fn push_needs_confirmation() {
        let mut app = demo::app();
        app.update(Action::OpenDetail); // keybar ↑2
        app.jobs.clear();
        app.update(Action::AskPush);
        let c = app.confirm.clone().expect("confirm popup");
        assert!(c.danger);
        assert!(c.lines[0].contains("main  →  origin/main"));
        assert!(app.jobs.is_empty(), "nothing runs before confirmation");
        app.update(Action::ConfirmYes);
        assert_eq!(
            app.jobs,
            [Job::Push {
                repo: c_path(&app),
                branch: "main".into(),
                has_upstream: true
            }]
        );
    }

    fn c_path(app: &App) -> PathBuf {
        app.detail.as_ref().unwrap().path.clone()
    }

    #[test]
    fn push_new_branch_uses_set_upstream_and_cancel_runs_nothing() {
        let mut app = demo::app();
        app.update(Action::MoveDown); // trikey: upstream 없음
        app.update(Action::OpenDetail);
        app.jobs.clear();
        app.update(Action::AskPush);
        let c = app.confirm.clone().unwrap();
        assert!(c
            .lines
            .iter()
            .any(|l| l.contains("git push -u origin feat/triple-tap")));
        app.update(Action::ConfirmNo);
        assert!(app.confirm.is_none());
        assert!(app.jobs.is_empty());
    }

    #[test]
    fn discard_asks_only_in_unstaged_panel() {
        let mut app = demo::app();
        app.update(Action::OpenDetail); // keybar: unstaged src/vault.rs +4 -1, ... notes.md
        app.jobs.clear();
        app.update(Action::AskDiscard);
        let c = app.confirm.clone().expect("confirm for tracked file");
        assert_eq!(c.verb, "Discard");
        assert!(c.danger);
        assert!(c.lines[0].contains("src/vault.rs") && c.lines[0].contains("+4 −1"));
        assert!(
            matches!(&c.job, Job::Discard { file, untracked: false, .. } if file == "src/vault.rs")
        );
        app.update(Action::ConfirmNo);

        // 맨 아래 untracked 파일
        app.update(Action::MoveBottom);
        app.update(Action::AskDiscard);
        let c = app.confirm.clone().unwrap();
        assert!(
            matches!(
                &c.job,
                Job::Discard {
                    untracked: true,
                    ..
                }
            ),
            "{c:?}"
        );
        assert!(c.lines[0].contains("untracked"));
        app.update(Action::ConfirmYes);
        assert!(app.jobs.iter().any(|j| matches!(j, Job::Discard { .. })));

        // Staged 패널에서는 아무것도 안 함
        app.jobs.clear();
        app.update(Action::NextPanel);
        app.update(Action::AskDiscard);
        assert!(app.confirm.is_none());
    }

    #[test]
    fn discard_done_logs() {
        let mut app = demo::app();
        app.update(Action::DiscardDone {
            repo: "/x/keybar".into(),
            file: "a.txt".into(),
            result: Ok(()),
        });
        app.update(Action::DiscardDone {
            repo: "/x/keybar".into(),
            file: "b.txt".into(),
            result: Err("b.txt has no unstaged changes".into()),
        });
        assert_eq!(app.log[1].message, "discarded a.txt (moved to Trash)");
        assert_eq!(app.log[1].kind, LogKind::Success);
        assert_eq!(app.log[0].kind, LogKind::Error);
    }

    #[test]
    fn pull_modal_targets_behind_repos() {
        let mut app = App::new();
        app.clock = "12:00:00".into();
        let mut diverged = *ok_info("/c", 2);
        diverged.ahead = 1;
        let mut no_up = *ok_info("/d", 4);
        no_up.upstream = None;
        app.repos = vec![*ok_info("/a", 0), *ok_info("/b", 3), diverged, no_up];
        app.update(Action::OpenPullModal);
        let m = app.push_modal.clone().unwrap();
        assert_eq!(m.kind, ModalKind::Pull);
        let rows: Vec<(&str, bool)> = m
            .rows
            .iter()
            .map(|r| (r.path.to_str().unwrap(), r.checked))
            .collect();
        assert_eq!(rows, [("/b", true), ("/c", false)]);
        app.jobs.clear();
        app.update(Action::ModalSubmit);
        assert!(app.jobs.contains(&Job::Pull("/b".into())));
        assert!(!app.jobs.contains(&Job::Pull("/c".into())));
        app.update(Action::PullDone {
            repo: "/b".into(),
            result: Ok(()),
            info: ok_info("/b", 0),
        });
        assert_eq!(
            app.push_modal.as_ref().unwrap().rows[0].state,
            PushState::Done
        );
        assert_eq!(app.log[0].message, "pulled 3 commits from origin/main");
        assert_eq!(app.repos[1].behind, 0);
        assert!(app.push_modal.as_ref().unwrap().finished());
    }

    #[test]
    fn pull_modal_empty_logs_hint() {
        let mut app = App::new();
        app.repos = vec![*ok_info("/a", 0)];
        app.update(Action::OpenPullModal);
        assert!(app.push_modal.is_none());
        assert_eq!(
            app.log[0].message,
            "nothing to pull — press f to fetch first"
        );
    }

    #[test]
    fn delete_merged_lists_only_deletable() {
        let mut app = demo::app();
        app.update(Action::OpenDetail); // keybar: fix/menu-flicker merged
        app.jobs.clear();
        app.update(Action::AskDeleteMerged);
        let c = app.confirm.clone().unwrap();
        assert_eq!(c.verb, "Delete 1");
        assert!(
            matches!(&c.job, Job::DeleteBranches { names, .. } if names == &["fix/menu-flicker"])
        );
    }

    #[test]
    fn push_modal_defaults_and_flow() {
        let mut app = demo::app();
        app.update(Action::OpenPushModal);
        let m = app.push_modal.clone().unwrap();
        let names: Vec<_> = m
            .rows
            .iter()
            .map(|r| (r.name.as_str(), r.checked))
            .collect();
        assert_eq!(
            names,
            [
                ("keybar", true),
                ("hanzi-deckbuilder", true),
                ("trikey", false),
                ("korean-pronunciation", false),
            ]
        );
        app.update(Action::ModalToggle); // keybar 해제
        assert_eq!(app.push_modal.as_ref().unwrap().checked_count(), 1);
        app.update(Action::ModalSelectAll);
        assert_eq!(app.push_modal.as_ref().unwrap().checked_count(), 4);
        app.update(Action::ModalSelectAll);
        assert_eq!(app.push_modal.as_ref().unwrap().checked_count(), 0);
        app.update(Action::ModalSubmit); // 0개면 아무것도 안 함
        assert!(app.jobs.is_empty());
        app.update(Action::ModalToggle); // keybar 다시 선택
        app.update(Action::ModalSubmit);
        assert_eq!(app.jobs.len(), 1);
        let path = app.push_modal.as_ref().unwrap().rows[0].path.clone();
        app.update(Action::ModalToggle); // 시작 후엔 선택 변경 안 됨
        assert_eq!(app.push_modal.as_ref().unwrap().checked_count(), 1);
        app.update(Action::PushDone {
            repo: path.clone(),
            branch: "main".into(),
            result: Err("rejected".into()),
            info: Box::new(RepoInfo {
                path,
                error: Some("x".into()),
                ..Default::default()
            }),
        });
        let m = app.push_modal.as_ref().unwrap();
        assert_eq!(m.rows[0].state, PushState::Failed("rejected".into()));
        assert!(m.finished());
        app.update(Action::ModalSubmit);
        assert!(app.push_modal.is_none());
    }

    #[test]
    fn single_g_then_timeout_opens_lazygit_double_g_jumps() {
        let mut app = demo::app();
        app.update(Action::MoveDown);
        app.update(Action::PressG);
        assert!(app.pending_g());
        app.update(Action::PressG);
        assert_eq!(app.selected_row(), Some(0));
        assert!(app.external.is_none(), "g g must not open lazygit");

        app.update(Action::PressG);
        app.update(Action::GTimeout);
        let ext = app.external.clone().expect("lazygit request");
        assert_eq!(ext.kind, ExternalKind::Lazygit);
        assert_eq!(ext.name, "keybar");
        app.update(Action::ExternalTaken);
        assert!(app.external.is_none());

        // g 없이 온 시간 초과는 무시
        app.update(Action::GTimeout);
        assert!(app.external.is_none());
    }

    #[test]
    fn external_targets_detail_repo_and_help_toggles() {
        let mut app = demo::app();
        app.update(Action::MoveDown); // trikey
        app.update(Action::OpenDetail);
        app.update(Action::CopyPath);
        assert_eq!(app.external.as_ref().unwrap().name, "trikey");
        app.update(Action::ShowHelp);
        assert_eq!(app.key_context(), KeyContext::Help);
        app.update(Action::CloseHelp);
        assert_eq!(app.key_context(), KeyContext::Detail);
    }

    #[test]
    fn commit_input_flow() {
        let mut app = demo::app();
        app.update(Action::MoveDown); // trikey: staged 없음
        app.update(Action::OpenDetail);
        app.update(Action::StartCommit);
        assert!(app.commit_input.is_none());
        assert!(app.log[0].message.starts_with("nothing staged"));

        app.update(Action::Back);
        app.update(Action::MoveUp); // keybar: Cargo.toml staged
        app.update(Action::OpenDetail);
        app.jobs.clear();
        app.update(Action::StartCommit);
        assert_eq!(app.key_context(), KeyContext::CommitInput);
        // 빈 메시지는 제출되지 않고 입력창 유지
        app.update(Action::CommitChar(' '));
        app.update(Action::CommitSubmit);
        assert!(app.commit_input.is_some());
        assert!(app.jobs.is_empty());
        for c in "fix: x".chars() {
            app.update(Action::CommitChar(c));
        }
        app.update(Action::CommitBackspace);
        app.update(Action::CommitChar('y'));
        app.update(Action::CommitSubmit);
        assert!(app.commit_input.is_none());
        assert!(matches!(&app.jobs[..], [Job::Commit { message, .. }] if message == "fix: y"));
    }

    #[test]
    fn commit_cancel_runs_nothing() {
        let mut app = demo::app();
        app.update(Action::OpenDetail);
        app.jobs.clear();
        app.update(Action::StartCommit);
        app.update(Action::CommitChar('x'));
        app.update(Action::CommitCancel);
        assert!(app.commit_input.is_none());
        assert!(app.jobs.is_empty());
    }

    #[test]
    fn tabs_load_once() {
        let mut app = demo::app();
        app.update(Action::OpenDetail);
        app.jobs.clear();
        app.update(Action::SetDetailTab(DetailTab::Commits));
        app.update(Action::MoveDown);
        let n = app
            .jobs
            .iter()
            .filter(|j| matches!(j, Job::LoadHistory(_)))
            .count();
        assert_eq!(n, 1, "history requested once while pending");
    }

    #[test]
    fn watched_change_refreshes_one_repo() {
        let mut app = App::new();
        app.repos = vec![*repo_at("/a"), *repo_at("/b")];
        app.jobs.clear();
        app.update(Action::RepoChanged("/a".into()));
        app.update(Action::RepoChanged("/a".into())); // 진행 중엔 한 번만
        app.update(Action::RepoChanged("/unknown".into()));
        let refreshes: Vec<_> = app
            .jobs
            .iter()
            .filter(|j| matches!(j, Job::RefreshRepo(_)))
            .collect();
        assert_eq!(refreshes, [&Job::RefreshRepo("/a".into())]);
        let mut changed = repo_at("/a");
        changed.modified = 2;
        app.update(Action::RepoRefreshed(changed));
        assert_eq!(app.repos[0].modified, 2);
        app.jobs.clear();
        app.update(Action::RepoChanged("/a".into()));
        assert!(app.jobs.iter().any(|j| matches!(j, Job::RefreshRepo(_))));
    }

    #[test]
    fn watching_slows_periodic_rescan() {
        let mut app = App::new();
        app.refresh_seconds = 10;
        app.watching = true;
        app.update(Action::ScanStarted { total: 0 });
        app.update(Action::ScanFinished { millis: 1 });
        let tick = |now| Action::Tick {
            now,
            clock: String::new(),
        };
        app.update(tick(60));
        assert!(!app.scan_requested);
        app.update(tick(WATCH_RESCAN_SECS as i64));
        assert!(app.scan_requested);
    }
}
