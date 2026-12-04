//! App 상태 + update(Action). 순수 로직, UI 없음.

use std::{collections::VecDeque, path::PathBuf};

use crate::{
    action::Action,
    scan::{
        repo::{RepoInfo, UnixTime},
        status::{self, Status},
    },
};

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

    /// 상태 변경은 이 함수 하나로만 한다.
    pub fn update(&mut self, action: Action) {
        let was_g = std::mem::take(&mut self.pending_g);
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
        }
    }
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
}
