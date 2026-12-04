//! 화면 3 — 일괄 push 확인 팝업 (DESIGN.md 5장).

use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Padding, Paragraph},
    Frame,
};
use unicode_width::UnicodeWidthStr;

use super::{
    theme,
    widgets::{centered, dim_background, key_badge, pad, truncate},
};
use crate::app::{PushModal, PushRow, PushState};

const WIDTH: u16 = 72;
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn draw(frame: &mut Frame, m: &PushModal, spinner: usize) {
    dim_background(frame);
    let inner_w = (WIDTH - 4) as usize;

    let mut lines: Vec<Line> = Vec::new();
    let n = m.rows.len();
    lines.push(Line::styled(
        format!(
            "{n} repo{} {} commits that only exist on this Mac.",
            if n == 1 { "" } else { "s" },
            if n == 1 { "has" } else { "have" }
        ),
        Style::new().fg(theme::DIM),
    ));
    lines.push(Line::raw(""));
    for (i, r) in m.rows.iter().enumerate() {
        lines.push(row_line(r, i == m.sel, inner_w, spinner));
    }
    lines.push(Line::styled(
        "─".repeat(inner_w),
        Style::new().fg(theme::BORDER),
    ));

    let dirty: Vec<&str> = m
        .rows
        .iter()
        .filter(|r| r.checked && r.dirty)
        .map(|r| r.name.as_str())
        .collect();
    if !dirty.is_empty() {
        let who = match dirty.as_slice() {
            [one] => format!("{one} also has"),
            [rest @ .., last] => format!("{} and {last} also have", rest.join(", ")),
            [] => unreachable!(),
        };
        lines.push(Line::styled(
            truncate(&format!("! {who} uncommitted changes."), inner_w),
            Style::new().fg(theme::DIRTY),
        ));
        lines.push(Line::styled(
            "  Only committed work is pushed — the changes stay local.",
            Style::new().fg(theme::DIM),
        ));
    }
    lines.push(Line::styled(
        "  New branches are pushed with git push -u origin <branch>.",
        Style::new().fg(theme::DIM),
    ));
    lines.push(Line::raw(""));
    lines.push(buttons(m));

    let height = lines.len() as u16 + 2;
    let area: Rect = centered(frame.area(), WIDTH, height);
    frame.render_widget(Clear, area);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme::UNPUSHED))
        .title(Span::styled(
            " Push unpushed commits ",
            Style::new()
                .fg(theme::UNPUSHED)
                .add_modifier(Modifier::BOLD),
        ))
        .padding(Padding::horizontal(1));
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// `[x] keybar               main → origin/main          ↑2 commits`
fn row_line(r: &PushRow, selected: bool, width: usize, spinner: usize) -> Line<'static> {
    let check = if r.checked {
        Span::styled("[x] ", Style::new().fg(theme::CLEAN))
    } else {
        Span::styled("[ ] ", Style::new().fg(theme::DIM))
    };
    let target = r.upstream.clone().unwrap_or_else(|| "new".into());
    let right: Span = match &r.state {
        PushState::Idle => match r.upstream {
            Some(_) => Span::styled(
                format!("↑{} commit{}", r.ahead, if r.ahead == 1 { "" } else { "s" }),
                Style::new().fg(theme::UNPUSHED),
            ),
            None => Span::styled("⊘ set up", Style::new().fg(theme::UNPUSHED)),
        },
        PushState::Pushing => Span::styled(
            format!("{} pushing…", SPINNER[spinner % SPINNER.len()]),
            Style::new().fg(theme::ACCENT),
        ),
        PushState::Pushed => Span::styled("✓ pushed", Style::new().fg(theme::CLEAN)),
        PushState::Failed(e) => Span::styled(
            truncate(&format!("✗ {e}"), 24),
            Style::new().fg(theme::DELETE),
        ),
    };
    let right_w = right.content.width();
    let name_w = 21;
    let branch_w = width.saturating_sub(4 + name_w + 1 + 2 + right_w);
    let line = Line::from(vec![
        check,
        Span::styled(pad(&r.name, name_w), Style::new().fg(theme::TEXT)),
        Span::raw(" "),
        Span::styled(
            pad(&format!("{} → {target}", r.branch), branch_w),
            Style::new().fg(theme::BRANCH),
        ),
        Span::raw("  "),
        right,
    ]);
    if selected {
        line.style(Style::new().bg(theme::SURFACE_SEL))
    } else {
        line
    }
}

fn buttons(m: &PushModal) -> Line<'static> {
    let push_label = if m.finished() {
        " ⏎  Close ".to_string()
    } else {
        let n = m.checked_count();
        format!(" ⏎  Push {n} repo{} ", if n == 1 { "" } else { "s" })
    };
    let active = m.finished() || (!m.started && m.checked_count() > 0);
    let push_style = if active {
        Style::new()
            .fg(theme::BG)
            .bg(theme::UNPUSHED)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(theme::DIM)
    };
    Line::from(vec![
        key_badge("esc"),
        Span::styled(" Cancel    ", Style::new().fg(theme::DIM)),
        Span::styled(push_label, push_style),
    ])
    .right_aligned()
}
