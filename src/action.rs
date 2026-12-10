//! Action — 키 입력·백그라운드 결과를 App 상태 변경으로 옮기는 단위.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use std::path::PathBuf;

use crate::{
    app::{DetailTab, StashItem, Tab},
    scan::{
        detail::DiffLine,
        repo::{CommitInfo, RepoInfo, UnixTime},
    },
};

/// 키를 해석하는 문맥 (같은 키도 화면마다 뜻이 다르다)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyContext {
    Dashboard,
    /// `/` 이름 필터 입력 중
    Filter,
    Detail,
    /// 확인 팝업
    Confirm,
    /// 일괄 push 팝업
    PushModal,
    /// 도움말 팝업 (아무 키나 닫기)
    Help,
    /// 커밋 메시지 입력 중
    CommitInput,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Quit,
    MoveUp,
    MoveDown,
    /// `g` — 두 번 연속이면 맨 위로
    PressG,
    MoveBottom,
    SetTab(Tab),
    CycleSort,
    StartFilter,
    FilterChar(char),
    FilterBackspace,
    FilterConfirm,
    FilterCancel,
    /// 확정된 이름 필터 지우기 (대시보드에서 `esc`)
    ClearFilter,
    /// `r` 로컬 재스캔
    Rescan,

    // ── 이벤트 루프·백그라운드에서 오는 것 ──
    /// 주기 신호: 현재 시각과 Log 용 `HH:MM:SS`
    Tick {
        now: UnixTime,
        clock: String,
    },
    /// main 이 스캔 스레드를 띄웠음 (요청 플래그를 내린다)
    ScanLaunched,
    ScanStarted {
        total: usize,
    },
    RepoScanned(Box<RepoInfo>),
    ScanFinished {
        millis: u64,
    },

    // ── 상세 화면 ──
    /// `⏎` 선택 저장소 상세 열기
    OpenDetail,
    /// `esc` 대시보드로
    Back,
    NextPanel,
    PrevPanel,
    SetDetailTab(DetailTab),
    /// diff 스크롤 (PgUp/PgDn)
    ScrollDiff(i32),
    /// `space` stage/unstage (확인 팝업)
    ToggleStage,

    // ── 확인 팝업 ──
    ConfirmYes,
    ConfirmNo,

    // ── 백그라운드 일 ──
    /// main 이 `App.jobs` 를 꺼내 갔음
    JobsTaken,
    DetailLoaded {
        path: PathBuf,
        result: Result<Box<RepoInfo>, String>,
    },
    DiffLoaded {
        repo: PathBuf,
        file: String,
        staged: bool,
        result: Result<Vec<DiffLine>, String>,
    },
    JobFailed {
        repo: PathBuf,
        message: String,
    },

    // ── 4단계: 네트워크·쓰기 ──
    /// `f` 모든 저장소 fetch
    FetchAll,
    /// `p` (상세) 현재 브랜치 push 확인
    AskPush,
    /// `d` (상세) 병합된 브랜치 삭제 확인
    AskDeleteMerged,
    /// `P` 일괄 push 팝업
    OpenPushModal,
    ModalToggle,
    ModalSelectAll,
    /// `⏎` push 시작, 끝났으면 닫기
    ModalSubmit,
    ModalClose,
    FetchDone {
        path: PathBuf,
        result: Result<(), String>,
        info: Box<RepoInfo>,
    },
    FetchAllDone {
        millis: u64,
    },
    PushDone {
        repo: PathBuf,
        branch: String,
        result: Result<(), String>,
        info: Box<RepoInfo>,
    },
    BranchesDeleted {
        repo: PathBuf,
        results: Vec<(String, Result<(), String>)>,
        info: Box<RepoInfo>,
    },

    // ── 5단계: 외부 도구·도움말 ──
    /// `o` 에디터로 열기
    OpenEditor,
    /// `t` 셸
    OpenShell,
    /// `g` lazygit (대시보드에선 `g` 뒤 잠시 기다려서 `g g` 와 구분)
    OpenLazygit,
    /// `y` 경로 복사
    CopyPath,
    /// `g` 를 한 번 누르고 시간이 지남 → lazygit
    GTimeout,
    ShowHelp,
    CloseHelp,
    /// main 이 `App.external` 을 꺼내 갔음
    ExternalTaken,
    /// 외부 명령 결과 (Log 용)
    ExternalDone {
        repo: String,
        result: Result<String, String>,
    },

    // ── 6단계: 커밋·이력·stash ──
    /// `c` (상세) 커밋 메시지 입력 시작
    StartCommit,
    CommitChar(char),
    CommitBackspace,
    CommitSubmit,
    CommitCancel,
    /// `z` (대시보드) 선택 저장소의 stash 보기
    ViewStash,
    CommitDone {
        repo: PathBuf,
        result: Result<String, String>,
        info: Box<RepoInfo>,
    },
    HistoryLoaded {
        repo: PathBuf,
        result: Result<Vec<CommitInfo>, String>,
    },
    StashesLoaded {
        repo: PathBuf,
        result: Result<Vec<StashItem>, String>,
    },
    StashDiffLoaded {
        repo: PathBuf,
        index: usize,
        result: Result<Vec<DiffLine>, String>,
    },
    /// 파일 감시: 이 저장소가 바뀌었다
    RepoChanged(PathBuf),
    /// 감시로 다시 읽은 저장소 하나
    RepoRefreshed(Box<RepoInfo>),

    // ── 7단계: 변경 버리기·일괄 pull ──
    /// `x` (상세 Unstaged) 선택 파일 변경 버리기 확인
    AskDiscard,
    DiscardDone {
        repo: PathBuf,
        file: String,
        result: Result<(), String>,
    },
    /// `F` 일괄 pull 팝업
    OpenPullModal,
    PullDone {
        repo: PathBuf,
        result: Result<(), String>,
        info: Box<RepoInfo>,
    },
}

impl Action {
    /// 키 입력을 Action 으로. 해당 없는 키는 None.
    pub fn from_key(key: KeyEvent, ctx: KeyContext) -> Option<Self> {
        if key.kind != KeyEventKind::Press {
            return None;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Some(Action::Quit);
        }
        match ctx {
            KeyContext::Confirm => match key.code {
                KeyCode::Enter | KeyCode::Char('y') => Some(Action::ConfirmYes),
                KeyCode::Esc | KeyCode::Char('n') => Some(Action::ConfirmNo),
                _ => None,
            },
            KeyContext::Help => Some(Action::CloseHelp),
            KeyContext::CommitInput => match key.code {
                KeyCode::Enter => Some(Action::CommitSubmit),
                KeyCode::Esc => Some(Action::CommitCancel),
                KeyCode::Backspace => Some(Action::CommitBackspace),
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    Some(Action::CommitChar(c))
                }
                _ => None,
            },
            KeyContext::PushModal => match key.code {
                KeyCode::Up | KeyCode::Char('k') => Some(Action::MoveUp),
                KeyCode::Down | KeyCode::Char('j') => Some(Action::MoveDown),
                KeyCode::Char(' ') => Some(Action::ModalToggle),
                KeyCode::Char('a') => Some(Action::ModalSelectAll),
                KeyCode::Enter => Some(Action::ModalSubmit),
                KeyCode::Esc => Some(Action::ModalClose),
                _ => None,
            },
            KeyContext::Filter => match key.code {
                KeyCode::Enter => Some(Action::FilterConfirm),
                KeyCode::Esc => Some(Action::FilterCancel),
                KeyCode::Backspace => Some(Action::FilterBackspace),
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    Some(Action::FilterChar(c))
                }
                _ => None,
            },
            KeyContext::Detail => match key.code {
                KeyCode::Char('q') => Some(Action::Quit),
                KeyCode::Esc => Some(Action::Back),
                KeyCode::Up | KeyCode::Char('k') => Some(Action::MoveUp),
                KeyCode::Down | KeyCode::Char('j') => Some(Action::MoveDown),
                KeyCode::Char('g') => Some(Action::OpenLazygit),
                KeyCode::Char('G') => Some(Action::MoveBottom),
                KeyCode::Tab => Some(Action::NextPanel),
                KeyCode::BackTab => Some(Action::PrevPanel),
                KeyCode::PageDown => Some(Action::ScrollDiff(10)),
                KeyCode::PageUp => Some(Action::ScrollDiff(-10)),
                KeyCode::Char(' ') => Some(Action::ToggleStage),
                KeyCode::Char('1') => Some(Action::SetDetailTab(DetailTab::Changes)),
                KeyCode::Char('2') => Some(Action::SetDetailTab(DetailTab::Branches)),
                KeyCode::Char('3') => Some(Action::SetDetailTab(DetailTab::Commits)),
                KeyCode::Char('4') => Some(Action::SetDetailTab(DetailTab::Stash)),
                KeyCode::Char('5') => Some(Action::SetDetailTab(DetailTab::Worktrees)),
                KeyCode::Char('r') => Some(Action::Rescan),
                KeyCode::Char('f') => Some(Action::FetchAll),
                KeyCode::Char('p') => Some(Action::AskPush),
                KeyCode::Char('d') => Some(Action::AskDeleteMerged),
                KeyCode::Char('o') => Some(Action::OpenEditor),
                KeyCode::Char('t') => Some(Action::OpenShell),
                KeyCode::Char('y') => Some(Action::CopyPath),
                KeyCode::Char('?') => Some(Action::ShowHelp),
                KeyCode::Char('c') => Some(Action::StartCommit),
                KeyCode::Char('x') => Some(Action::AskDiscard),
                _ => None,
            },
            KeyContext::Dashboard => match key.code {
                KeyCode::Char('q') => Some(Action::Quit),
                KeyCode::Up | KeyCode::Char('k') => Some(Action::MoveUp),
                KeyCode::Down | KeyCode::Char('j') => Some(Action::MoveDown),
                KeyCode::Char('g') => Some(Action::PressG),
                KeyCode::Char('G') => Some(Action::MoveBottom),
                KeyCode::Char('1') => Some(Action::SetTab(Tab::All)),
                KeyCode::Char('2') => Some(Action::SetTab(Tab::Dirty)),
                KeyCode::Char('3') => Some(Action::SetTab(Tab::Unpushed)),
                KeyCode::Char('4') => Some(Action::SetTab(Tab::Stale)),
                KeyCode::Char('s') => Some(Action::CycleSort),
                KeyCode::Char('/') => Some(Action::StartFilter),
                KeyCode::Esc => Some(Action::ClearFilter),
                KeyCode::Char('r') => Some(Action::Rescan),
                KeyCode::Enter => Some(Action::OpenDetail),
                KeyCode::Char('f') => Some(Action::FetchAll),
                KeyCode::Char('P') => Some(Action::OpenPushModal),
                KeyCode::Char('F') => Some(Action::OpenPullModal),
                KeyCode::Char('z') => Some(Action::ViewStash),
                KeyCode::Char('o') => Some(Action::OpenEditor),
                KeyCode::Char('t') => Some(Action::OpenShell),
                KeyCode::Char('y') => Some(Action::CopyPath),
                KeyCode::Char('?') => Some(Action::ShowHelp),
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(c: KeyCode) -> KeyEvent {
        KeyEvent::new(c, KeyModifiers::NONE)
    }

    #[test]
    fn q_and_ctrl_c_quit() {
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(
            Action::from_key(key(KeyCode::Char('q')), KeyContext::Dashboard),
            Some(Action::Quit)
        );
        assert_eq!(
            Action::from_key(ctrl_c, KeyContext::Dashboard),
            Some(Action::Quit)
        );
        assert_eq!(
            Action::from_key(ctrl_c, KeyContext::Filter),
            Some(Action::Quit)
        );
    }

    #[test]
    fn filtering_turns_letters_into_input() {
        assert_eq!(
            Action::from_key(key(KeyCode::Char('q')), KeyContext::Filter),
            Some(Action::FilterChar('q'))
        );
        assert_eq!(
            Action::from_key(key(KeyCode::Char('j')), KeyContext::Filter),
            Some(Action::FilterChar('j'))
        );
        assert_eq!(
            Action::from_key(key(KeyCode::Esc), KeyContext::Filter),
            Some(Action::FilterCancel)
        );
    }

    #[test]
    fn navigation_keys() {
        assert_eq!(
            Action::from_key(key(KeyCode::Char('j')), KeyContext::Dashboard),
            Some(Action::MoveDown)
        );
        assert_eq!(
            Action::from_key(key(KeyCode::Up), KeyContext::Dashboard),
            Some(Action::MoveUp)
        );
        assert_eq!(
            Action::from_key(key(KeyCode::Char('3')), KeyContext::Dashboard),
            Some(Action::SetTab(Tab::Unpushed))
        );
    }

    #[test]
    fn same_key_differs_by_context() {
        let space = key(KeyCode::Char(' '));
        assert_eq!(
            Action::from_key(space, KeyContext::Detail),
            Some(Action::ToggleStage)
        );
        assert_eq!(Action::from_key(space, KeyContext::Dashboard), None);
        let esc = key(KeyCode::Esc);
        assert_eq!(
            Action::from_key(esc, KeyContext::Detail),
            Some(Action::Back)
        );
        assert_eq!(
            Action::from_key(esc, KeyContext::Confirm),
            Some(Action::ConfirmNo)
        );
        let enter = key(KeyCode::Enter);
        assert_eq!(
            Action::from_key(enter, KeyContext::Dashboard),
            Some(Action::OpenDetail)
        );
        assert_eq!(
            Action::from_key(enter, KeyContext::Confirm),
            Some(Action::ConfirmYes)
        );
        // 팝업이 떠 있으면 q 로 종료되지 않는다
        assert_eq!(
            Action::from_key(key(KeyCode::Char('q')), KeyContext::Confirm),
            None
        );
    }
}
