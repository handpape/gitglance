//! 공통 위젯: 제목 달린 Block, 키 힌트 바, sparkline 문자열, 문자열 도우미.

use ratatui::{
    layout::{Constraint, Flex, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Padding, Paragraph},
    Frame,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::theme;
use crate::scan::repo::UnixTime;

/// 둥근 테두리 패널. 포커스면 ACCENT, 아니면 BORDER (제목은 TEXT).
pub fn panel(title: &str, focused: bool) -> Block<'static> {
    let (border, title_color) = if focused {
        (theme::ACCENT, theme::ACCENT)
    } else {
        (theme::BORDER, theme::TEXT)
    };
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(border))
        .title(Span::styled(
            format!(" {title} "),
            Style::new().fg(title_color).bold(),
        ))
}

/// 키 배지: 글자 BG, 배경 DIM, 앞뒤 공백 1칸
pub fn key_badge(key: &str) -> Span<'static> {
    Span::styled(
        format!(" {key} "),
        Style::new().fg(theme::BG).bg(theme::DIM),
    )
}

/// 키 힌트 바. 폭이 모자라면 뒤에서부터 빼되 `?`(help) 는 항상 남긴다.
pub fn key_hints(items: &[(&str, &str)], width: u16) -> Line<'static> {
    let item_width = |(k, d): &(&str, &str)| k.width() + 2 + 1 + d.width();
    let mut keep: Vec<(&str, &str)> = items.to_vec();
    let total = |v: &[(&str, &str)]| -> usize {
        1 + v.iter().map(item_width).sum::<usize>() + 2 * v.len().saturating_sub(1)
    };
    while total(&keep) > width as usize {
        match keep.iter().rposition(|(k, _)| *k != "?") {
            Some(i) => {
                keep.remove(i);
            }
            None => break,
        }
    }
    let mut spans = vec![Span::raw(" ")];
    for (i, (k, d)) in keep.iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw("  "));
        }
        spans.push(key_badge(k));
        spans.push(Span::styled(format!(" {d}"), Style::new().fg(theme::DIM)));
    }
    Line::from(spans)
}

/// 14일 커밋 수 → `▁▂▃▄▅▆▇█`. index = min(7, count * 2)
pub fn sparkline(counts: &[u32]) -> String {
    const BLOCKS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    counts
        .iter()
        .map(|&c| BLOCKS[(c.saturating_mul(2)).min(7) as usize])
        .collect()
}

/// 표시 폭 기준으로 자르고 넘치면 `…`
pub fn truncate(s: &str, max: usize) -> String {
    if s.width() <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut w = 0;
    for ch in s.chars() {
        let cw = ch.width().unwrap_or(0);
        if w + cw > max - 1 {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push('…');
    out
}

/// 표시 폭 기준 오른쪽 공백 채우기
pub fn pad(s: &str, width: usize) -> String {
    let t = truncate(s, width);
    let fill = width.saturating_sub(t.width());
    format!("{t}{}", " ".repeat(fill))
}

/// 경과 시간: `12m`, `5h`, `3d`, `9w`, `2y`. 60일 미만은 일 단위 (시안 기준).
pub fn age(now: UnixTime, then: UnixTime) -> String {
    let s = (now - then).max(0);
    let (m, h, d) = (s / 60, s / 3600, s / 86_400);
    if h < 1 {
        format!("{}m", m.max(1))
    } else if d < 1 {
        format!("{h}h")
    } else if d < 60 {
        format!("{d}d")
    } else if d < 365 {
        format!("{}w", d / 7)
    } else {
        format!("{}y", d / 365)
    }
}

/// 섹션 제목 + 나머지 폭을 BORDER 색 `─` 로 채운 줄: `Changes (4) ───────`
pub fn section_header(title: String, width: usize) -> Line<'static> {
    let rule = width.saturating_sub(title.width() + 1);
    Line::from(vec![
        Span::styled(title, Style::new().fg(theme::DIM)),
        Span::raw(" "),
        Span::styled("─".repeat(rule), Style::new().fg(theme::BORDER)),
    ])
}

/// 뒤 화면을 흐리게 (팝업 아래)
pub fn dim_background(frame: &mut Frame) {
    let area = frame.area();
    let buf = frame.buffer_mut();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buf[(x, y)];
            cell.modifier.insert(Modifier::DIM);
        }
    }
}

/// 가운데 팝업 영역
pub fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let [v] = Layout::vertical([Constraint::Length(height.min(area.height))])
        .flex(Flex::Center)
        .areas(area);
    let [h] = Layout::horizontal([Constraint::Length(width.min(area.width))])
        .flex(Flex::Center)
        .areas(v);
    h
}

/// 커밋 메시지 입력 팝업
pub fn commit_popup(frame: &mut Frame, files: &[String], input: &str) {
    dim_background(frame);
    let shown = files.len().min(6);
    let height = shown as u16 + u16::from(files.len() > shown) + 7;
    let area = centered(frame.area(), 68, height);
    frame.render_widget(Clear, area);
    let n = files.len();
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme::ACCENT))
        .title(Span::styled(
            format!(" Commit {n} staged file{} ", if n == 1 { "" } else { "s" }),
            Style::new().fg(theme::ACCENT).add_modifier(Modifier::BOLD),
        ))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let width = inner.width as usize;
    let mut lines: Vec<Line> = vec![Line::raw("")];
    lines.extend(files.iter().take(shown).map(|f| {
        Line::from(vec![
            Span::styled("  M  ", Style::new().fg(theme::CLEAN)),
            Span::styled(
                truncate(f, width.saturating_sub(5)),
                Style::new().fg(theme::DIM),
            ),
        ])
    }));
    if files.len() > shown {
        lines.push(Line::styled(
            format!("  … {} more", files.len() - shown),
            Style::new().fg(theme::DIM),
        ));
    }
    lines.push(Line::raw(""));
    // 입력이 길면 끝부분이 보이게
    let visible: String = {
        let max = width.saturating_sub(4);
        let mut chars: Vec<char> = input.chars().collect();
        while chars.iter().collect::<String>().width() > max {
            chars.remove(0);
        }
        chars.into_iter().collect()
    };
    lines.push(Line::from(vec![
        Span::styled(
            "> ",
            Style::new().fg(theme::ACCENT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(visible, Style::new().fg(theme::TEXT)),
        Span::styled("▏", Style::new().fg(theme::ACCENT)),
    ]));
    lines.push(Line::raw(""));
    lines.push(
        Line::from(vec![
            key_badge("esc"),
            Span::styled(" Cancel    ", Style::new().fg(theme::DIM)),
            Span::styled(
                " ⏎  Commit ",
                Style::new()
                    .fg(theme::BG)
                    .bg(if input.trim().is_empty() {
                        theme::DIM
                    } else {
                        theme::ACCENT
                    })
                    .add_modifier(Modifier::BOLD),
            ),
        ])
        .right_aligned(),
    );
    frame.render_widget(Paragraph::new(lines), inner);
}

/// 도움말 팝업: 화면별 키 전체
pub fn help_popup(frame: &mut Frame, screen: crate::app::Screen) {
    use crate::app::Screen;
    const DASHBOARD: &[(&str, &str)] = &[
        ("↑↓ / j k", "move"),
        ("g g / G", "first / last"),
        ("⏎", "open repository"),
        ("1-4", "tabs: all, dirty, unpushed, stale"),
        ("s", "sort: activity, status, name"),
        ("/", "filter by name (esc clears)"),
        ("r", "rescan (local)"),
        ("f", "fetch all"),
        ("P", "push unpushed"),
        ("F", "pull behind (fast-forward only)"),
        ("o", "open in editor"),
        ("t", "shell in repository"),
        ("g", "lazygit"),
        ("y", "copy path"),
        ("z", "view stash"),
        ("q", "quit"),
    ];
    const DETAIL: &[(&str, &str)] = &[
        ("⇥ / ⇧⇥", "switch panel"),
        ("↑↓ / j k", "move · scroll diff"),
        ("PgUp PgDn", "scroll diff"),
        ("1-5", "tabs (5 worktrees)"),
        ("space", "stage / unstage"),
        ("c", "commit staged files"),
        ("p", "push current branch"),
        ("d", "delete merged branches"),
        ("x", "discard unstaged file (to Trash)"),
        ("f / r", "fetch all / rescan"),
        ("o / t / y", "editor / shell / copy path"),
        ("g", "lazygit"),
        ("esc", "back"),
        ("q", "quit"),
    ];
    let keys = match screen {
        Screen::Dashboard => DASHBOARD,
        Screen::Detail => DETAIL,
    };
    dim_background(frame);
    let height = keys.len() as u16 + 4;
    let area = centered(frame.area(), 56, height);
    frame.render_widget(Clear, area);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(theme::ACCENT))
        .title(Span::styled(
            " Keys ",
            Style::new().fg(theme::ACCENT).add_modifier(Modifier::BOLD),
        ))
        .title_bottom(
            Line::from(Span::styled(
                " any key to close ",
                Style::new().fg(theme::DIM),
            ))
            .right_aligned(),
        )
        .padding(Padding::new(2, 2, 1, 0));
    let lines: Vec<Line> = keys
        .iter()
        .map(|(k, d)| {
            Line::from(vec![
                Span::styled(format!("{k:<12}"), Style::new().fg(theme::ACCENT)),
                Span::styled(d.to_string(), Style::new().fg(theme::TEXT)),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// 확인 팝업: 제목, 본문 줄, `esc Cancel  ⏎ <verb>` 버튼.
pub fn confirm_popup(frame: &mut Frame, title: &str, body: &[String], verb: &str, danger: bool) {
    dim_background(frame);
    let color = if danger {
        theme::UNPUSHED
    } else {
        theme::ACCENT
    };
    let width = body
        .iter()
        .map(|l| l.width())
        .chain([title.width() + 4, verb.width() + 24])
        .max()
        .unwrap_or(20)
        .clamp(40, 72) as u16
        + 4;
    let height = body.len() as u16 + 5;
    let area = centered(frame.area(), width, height);
    frame.render_widget(Clear, area);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(color))
        .title(Span::styled(
            format!(" {title} "),
            Style::new().fg(color).add_modifier(Modifier::BOLD),
        ))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut lines: Vec<Line> = vec![Line::raw("")];
    lines.extend(
        body.iter()
            .map(|l| Line::styled(l.clone(), Style::new().fg(theme::TEXT))),
    );
    lines.push(Line::raw(""));
    lines.push(
        Line::from(vec![
            key_badge("esc"),
            Span::styled(" Cancel    ", Style::new().fg(theme::DIM)),
            Span::styled(
                format!(" ⏎  {verb} "),
                Style::new()
                    .fg(theme::BG)
                    .bg(color)
                    .add_modifier(Modifier::BOLD),
            ),
        ])
        .right_aligned(),
    );
    frame.render_widget(Paragraph::new(lines), inner);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparkline_levels() {
        assert_eq!(sparkline(&[0, 1, 2, 3, 4, 9]), "▁▃▅▇██");
    }

    #[test]
    fn truncate_with_ellipsis() {
        assert_eq!(truncate("vocab-answer-extractor", 10), "vocab-ans…");
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(truncate("한글이름저장소", 7), "한글이…");
    }

    #[test]
    fn age_units() {
        assert_eq!(age(1000, 1000), "1m");
        assert_eq!(age(12 * 60, 0), "12m");
        assert_eq!(age(5 * 3600, 0), "5h");
        assert_eq!(age(3 * 86_400, 0), "3d");
        assert_eq!(age(58 * 86_400, 0), "58d");
        assert_eq!(age(63 * 86_400, 0), "9w");
        assert_eq!(age(800 * 86_400, 0), "2y");
    }

    #[test]
    fn hints_drop_from_back_but_keep_help() {
        let items = [("a", "aaaa"), ("b", "bbbb"), ("?", "help"), ("q", "quit")];
        let text = |w| -> String {
            key_hints(&items, w)
                .spans
                .iter()
                .map(|s| s.content.to_string())
                .collect()
        };
        assert!(text(200).contains("q  quit"));
        let narrow = text(22);
        assert!(narrow.contains("? "), "{narrow}");
        assert!(!narrow.contains("quit"), "{narrow}");
    }
}
