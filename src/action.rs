//! Action — 키 입력·백그라운드 결과를 App 상태 변경으로 옮기는 단위.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::{app::Tab, scan::repo::RepoInfo, scan::repo::UnixTime};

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
}

impl Action {
    /// 키 입력을 Action 으로. `filtering` 이면 `/` 이름 필터 입력 중.
    pub fn from_key(key: KeyEvent, filtering: bool) -> Option<Self> {
        if key.kind != KeyEventKind::Press {
            return None;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Some(Action::Quit);
        }
        if filtering {
            return match key.code {
                KeyCode::Enter => Some(Action::FilterConfirm),
                KeyCode::Esc => Some(Action::FilterCancel),
                KeyCode::Backspace => Some(Action::FilterBackspace),
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    Some(Action::FilterChar(c))
                }
                _ => None,
            };
        }
        match key.code {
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
            _ => None,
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
            Action::from_key(key(KeyCode::Char('q')), false),
            Some(Action::Quit)
        );
        assert_eq!(Action::from_key(ctrl_c, false), Some(Action::Quit));
        assert_eq!(Action::from_key(ctrl_c, true), Some(Action::Quit));
    }

    #[test]
    fn filtering_turns_letters_into_input() {
        assert_eq!(
            Action::from_key(key(KeyCode::Char('q')), true),
            Some(Action::FilterChar('q'))
        );
        assert_eq!(
            Action::from_key(key(KeyCode::Char('j')), true),
            Some(Action::FilterChar('j'))
        );
        assert_eq!(
            Action::from_key(key(KeyCode::Esc), true),
            Some(Action::FilterCancel)
        );
    }

    #[test]
    fn navigation_keys() {
        assert_eq!(
            Action::from_key(key(KeyCode::Char('j')), false),
            Some(Action::MoveDown)
        );
        assert_eq!(
            Action::from_key(key(KeyCode::Up), false),
            Some(Action::MoveUp)
        );
        assert_eq!(
            Action::from_key(key(KeyCode::Char('3')), false),
            Some(Action::SetTab(Tab::Unpushed))
        );
    }
}
