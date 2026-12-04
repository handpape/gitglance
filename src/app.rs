//! App 상태 + update(Action). 순수 로직, UI 없음.

use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
};

use crate::{
    action::{Action, KeyContext},
    scan::{
        detail::{DiffLine, DiffLineKind},
        repo::{FileChange, RepoInfo, UnixTime},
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
}

impl DetailTab {
    pub const ALL: [DetailTab; 4] = [
        DetailTab::Changes,
        DetailTab::Branches,
        DetailTab::Commits,
        DetailTab::Stash,
    ];

    pub fn title(self) -> &'static str {
        match self {
            DetailTab::Changes => "1 Changes",
            DetailTab::Branches => "2 Branches",
            DetailTab::Commits => "3 Commits",
            DetailTab::Stash => "4 Stash",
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
}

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
        if self.confirm.is_some() {
            KeyContext::Confirm
        } else if self.filter_input.is_some() {
            KeyContext::Filter
        } else if self.screen == Screen::Detail {
            KeyContext::Detail
        } else {
            KeyContext::Dashboard
        }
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
        });
        self.screen = Screen::Detail;
    }

    /// 상세 화면의 선택 값을 목록 길이에 맞춘다.
    fn clamp_detail(&mut self) {
        let lens = self
            .detail_repo()
            .map(|r| (r.unstaged.len(), r.staged.len(), r.branches.len()));
        let (Some(d), Some((u, st, b))) = (self.detail.as_mut(), lens) else {
            return;
        };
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
        let (Some(d), Some((u, st, b))) = (self.detail.as_mut(), lens) else {
            return;
        };
        let (sel, len) = match d.focus {
            Panel::Unstaged => (&mut d.unstaged_sel, u),
            Panel::Staged => (&mut d.staged_sel, st),
            Panel::Branches => (&mut d.branch_sel, b),
            Panel::Diff => (&mut d.diff_scroll, diff_len),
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
                let due = self
                    .last_scan
                    .is_some_and(|t| now - t >= self.refresh_seconds as i64);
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
            // 상세 화면 전용 키는 대시보드에서 무시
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
}
