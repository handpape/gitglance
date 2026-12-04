//! draw(frame, &app) — UI 는 &App 만 읽는다.

pub mod dashboard;
pub mod detail;
pub mod push_modal;
pub mod theme;
pub mod widgets;

use ratatui::{
    layout::{Constraint, Layout},
    style::Style,
    text::{Line, Span},
    Frame,
};

use crate::app::App;

/// 0단계: 헤더 배지와 종료 힌트만 있는 빈 화면.
pub fn draw(frame: &mut Frame, _app: &App) {
    let [header, _body, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    let badge = Span::styled(
        " gitglance ",
        Style::new().fg(theme::BG).bg(theme::ACCENT).bold(),
    );
    frame.render_widget(Line::from(vec![Span::raw(" "), badge]), header);

    let hint = Line::from(vec![
        Span::raw(" "),
        Span::styled(" q ", Style::new().fg(theme::BG).bg(theme::DIM)),
        Span::styled(" quit", Style::new().fg(theme::DIM)),
    ]);
    frame.render_widget(hint, keys);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn empty_screen_renders() {
        let mut terminal = Terminal::new(TestBackend::new(40, 5)).unwrap();
        terminal.draw(|f| draw(f, &App::new())).unwrap();
        let buf = terminal.backend().buffer();
        let row = |y: u16| -> String { (0..40).map(|x| buf[(x, y)].symbol()).collect() };
        assert!(row(0).contains("gitglance"));
        assert!(row(4).contains("q  quit"));
    }
}
