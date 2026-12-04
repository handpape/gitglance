//! 화면 3 — 일괄 push 확인 팝업 (DESIGN.md 5장). 같은 틀로 일괄 pull 팝업도 그린다.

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
use crate::app::{ModalKind, PushModal, PushRow, PushState};

const WIDTH: u16 = 72;
const SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

pub fn draw(frame: &mut Frame, m: &PushModal, spinner: usize) {
    dim_background(frame);
    let inner_w = (WIDTH - 4) as usize;

    let mut lines: Vec<Line> = Vec::new();
    let n = m.rows.len();
    let (s, has, are) = if n == 1 {
        ("", "has", "is")
    } else {
        ("s", "have", "are")
    };
    let intro = match m.kind {
        ModalKind::Push => format!("{n} repo{s} {has} commits that only exist on this Mac."),
        ModalKind::Pull => format!("{n} repo{s} {are} behind their upstream (as of last fetch)."),
    };
    lines.push(Line::styled(intro, Style::new().fg(theme::DIM)));
    lines.push(Line::raw(""));
    for (i, r) in m.rows.iter().enumerate() {
        lines.push(row_line(m.kind, r, i == m.sel, inner_w, spinner));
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
        let note = match m.kind {
            ModalKind::Push => "  Only committed work is pushed — the changes stay local.",
            ModalKind::Pull => "  Pull stops if they would be overwritten.",
        };
        lines.push(Line::styled(note, Style::new().fg(theme::DIM)));
    }
    let footer = match m.kind {
        ModalKind::Push => "  New branches are pushed with git push -u origin <branch>.",
        ModalKind::Pull => "  Runs git pull --ff-only — never merges or rebases.",
    };
    lines.push(Line::styled(footer, Style::new().fg(theme::DIM)));
    lines.push(Line::raw(""));
    lines.push(buttons(m));

    let height = lines.len() as u16 + 2;
    let area: Rect = centered(frame.area(), WIDTH, height);
    frame.render_widget(Clear, area);
    let (color, title) = match m.kind {
        ModalKind::Push => (theme::UNPUSHED, " Push unpushed commits "),
        ModalKind::Pull => (theme::BEHIND, " Pull behind repos "),
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(color))
        .title(Span::styled(
            title,
            Style::new().fg(color).add_modifier(Modifier::BOLD),
        ))
        .padding(Padding::horizontal(1));
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// `[x] keybar               main → origin/main          ↑2 commits`
/// pull: `[x] vocab-answer-extractor  main ← origin/main          ↓3 commits`
fn row_line(
    kind: ModalKind,
    r: &PushRow,
    selected: bool,
    width: usize,
    spinner: usize,
) -> Line<'static> {
    let check = if r.checked {
        Span::styled("[x] ", Style::new().fg(theme::CLEAN))
    } else {
        Span::styled("[ ] ", Style::new().fg(theme::DIM))
    };
    let target = r.upstream.clone().unwrap_or_else(|| "new".into());
    let (running, done) = match kind {
        ModalKind::Push => ("pushing…", "✓ pushed"),
        ModalKind::Pull => ("pulling…", "✓ pulled"),
    };
    let plural = |n: usize| if n == 1 { "" } else { "s" };
    let right: Span = match &r.state {
        PushState::Idle => match (kind, &r.upstream) {
            (ModalKind::Push, Some(_)) => Span::styled(
                format!("↑{} commit{}", r.ahead, plural(r.ahead)),
                Style::new().fg(theme::UNPUSHED),
            ),
            (ModalKind::Push, None) => Span::styled("⊘ set up", Style::new().fg(theme::UNPUSHED)),
            (ModalKind::Pull, _) if r.ahead > 0 => Span::styled(
                format!("↓{} ↑{} diverged", r.behind, r.ahead),
                Style::new().fg(theme::UNPUSHED),
            ),
            (ModalKind::Pull, _) => Span::styled(
                format!("↓{} commit{}", r.behind, plural(r.behind)),
                Style::new().fg(theme::BEHIND),
            ),
        },
        PushState::Running => Span::styled(
            format!("{} {running}", SPINNER[spinner % SPINNER.len()]),
            Style::new().fg(theme::ACCENT),
        ),
        PushState::Done => Span::styled(done, Style::new().fg(theme::CLEAN)),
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
            pad(
                &match kind {
                    ModalKind::Push => format!("{} → {target}", r.branch),
                    ModalKind::Pull => format!("{} ← {target}", r.branch),
                },
                branch_w,
            ),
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
        let verb = match m.kind {
            ModalKind::Push => "Push",
            ModalKind::Pull => "Pull",
        };
        format!(" ⏎  {verb} {n} repo{} ", if n == 1 { "" } else { "s" })
    };
    let active = m.finished() || (!m.started && m.checked_count() > 0);
    let color = match m.kind {
        ModalKind::Push => theme::UNPUSHED,
        ModalKind::Pull => theme::BEHIND,
    };
    let push_style = if active {
        Style::new()
            .fg(theme::BG)
            .bg(color)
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
