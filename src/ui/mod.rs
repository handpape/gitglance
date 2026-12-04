//! draw(frame, &app) — UI 는 &App 만 읽는다.

pub mod dashboard;
pub mod detail;
pub mod push_modal;
pub mod theme;
pub mod widgets;

use ratatui::Frame;

use crate::app::App;

pub fn draw(frame: &mut Frame, app: &App) {
    dashboard::draw(frame, app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{action::Action, app::Tab, demo};
    use ratatui::{backend::TestBackend, style::Color, Terminal};

    fn render(app: &App) -> Terminal<TestBackend> {
        let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        terminal
    }

    /// 경로는 홈 디렉터리 기준이라 머신마다 같다 (`~/dev/...`).
    #[test]
    fn snapshot_dashboard_default() {
        insta::assert_snapshot!(render(&demo::app()).backend());
    }

    #[test]
    fn snapshot_dashboard_dirty_tab() {
        let mut app = demo::app();
        app.update(Action::SetTab(Tab::Dirty));
        insta::assert_snapshot!(render(&app).backend());
    }

    #[test]
    fn snapshot_dashboard_filter_typing() {
        let mut app = demo::app();
        app.update(Action::StartFilter);
        for c in "chin".chars() {
            app.update(Action::FilterChar(c));
        }
        insta::assert_snapshot!(render(&app).backend());
    }

    #[test]
    fn empty_filter_shows_message() {
        let mut app = demo::app();
        app.update(Action::StartFilter);
        app.update(Action::FilterChar('z'));
        app.update(Action::FilterChar('z'));
        let t = render(&app);
        let text: String = t
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.contains("No repositories match this filter."));
    }

    /// 스냅샷은 글자만 비교하므로 핵심 색은 따로 확인한다.
    #[test]
    fn key_colors() {
        let t = render(&demo::app());
        let buf = t.backend().buffer();
        let find = |needle: &str| -> (u16, u16) {
            for y in 0..40u16 {
                let row: String = (0..160u16)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect();
                if let Some(byte) = row.find(needle) {
                    return (row[..byte].chars().count() as u16, y);
                }
            }
            panic!("{needle} not found");
        };
        // 배지
        let (x, y) = find("gitglance");
        assert_eq!(buf[(x, y)].bg, theme::ACCENT);
        assert_eq!(buf[(x, y)].fg, theme::BG);
        // 선택 행 배경 + 마커
        let (x, y) = find("▶");
        assert_eq!(buf[(x, y)].fg, theme::ACCENT);
        assert_eq!(buf[(x + 3, y)].bg, theme::SURFACE_SEL);
        // 상태 색
        let (x, y) = find("↓ behind");
        assert_eq!(buf[(x, y)].fg, theme::BEHIND);
        let (x, y) = find("◌ idle");
        assert_eq!(buf[(x, y)].fg, theme::DIM);
        // stale LAST 칸은 주황
        let (x, y) = find("58d");
        assert_eq!(buf[(x, y)].fg, theme::UNPUSHED);
        // 활성 탭
        let (x, y) = find("1 All 14");
        assert_eq!(buf[(x, y)].bg, theme::ACCENT);
        let (x, y) = find("2 Dirty 5");
        assert_eq!(buf[(x, y)].bg, Color::Reset);
    }

    /// 높이가 모자라면 Details 섹션이 `… N more` 로 줄고, 작은 크기에서도 패닉하지 않는다.
    #[test]
    fn details_shrink_and_small_sizes() {
        let mut app = demo::app();
        app.update(Action::MoveDown); // trikey: 파일 5개
        let mut terminal = Terminal::new(TestBackend::new(160, 22)).unwrap();
        terminal.draw(|f| draw(f, &app)).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.contains("more"), "expected '… N more'");
        for (w, h) in [(100, 28), (79, 20), (20, 5), (1, 1)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| draw(f, &app)).unwrap();
        }
    }
}
