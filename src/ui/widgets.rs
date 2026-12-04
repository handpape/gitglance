//! 공통 위젯: 제목 달린 Block, 키 힌트 바, sparkline 문자열, 문자열 도우미.

use std::path::Path;

use ratatui::{
    style::Style,
    text::{Line, Span},
    widgets::{Block, BorderType},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::theme;
use crate::scan::repo::UnixTime;

/// 둥근 테두리 패널. 포커스면 ACCENT, 아니면 BORDER (제목은 TEXT).
pub fn panel<'a>(title: &'a str, focused: bool) -> Block<'a> {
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

/// 홈 디렉터리를 `~` 로 줄인 표시용 경로
pub fn display_path(path: &Path) -> String {
    if let Some(home) = dirs::home_dir() {
        if let Ok(rest) = path.strip_prefix(&home) {
            return if rest.as_os_str().is_empty() {
                "~".into()
            } else {
                format!("~/{}", rest.display())
            };
        }
    }
    path.display().to_string()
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
