//! linked worktree 표시 (DESIGN 3장 WT 칸·Details Worktrees, 4장 Worktrees 탭).

use std::path::Path;

use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Padding, Paragraph},
    Frame,
};

use super::{
    theme,
    widgets::{pad, panel, truncate},
};
use crate::{
    app::DetailState,
    scan::{
        display_path,
        repo::{RepoInfo, WorktreeInfo},
    },
};

/// 대시보드 WT 칸 폭
pub const WT_WIDTH: u16 = 4;

/// WT 칸: `⎇2` (BRANCH), 주의가 있으면 `⎇2!` (UNPUSHED), 없으면 `·`
pub fn badge(r: &RepoInfo) -> Span<'static> {
    let n = r.worktrees.len();
    if n == 0 {
        return Span::styled("·", Style::new().fg(theme::FAINT));
    }
    if r.worktrees.iter().any(WorktreeInfo::needs_attention) {
        Span::styled(format!("⎇{n}!"), Style::new().fg(theme::UNPUSHED))
    } else {
        Span::styled(format!("⎇{n}"), Style::new().fg(theme::BRANCH))
    }
}

/// `!2 ~3 ?1` — 대시보드 CHANGES 칸과 같은 모양
fn changes_text(conflicted: usize, modified: usize, untracked: usize) -> Option<String> {
    let mut parts = Vec::new();
    if conflicted > 0 {
        parts.push(format!("!{conflicted}"));
    }
    if modified > 0 {
        parts.push(format!("~{modified}"));
    }
    if untracked > 0 {
        parts.push(format!("?{untracked}"));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn changes_span(conflicted: usize, modified: usize, untracked: usize, w: usize) -> Span<'static> {
    match changes_text(conflicted, modified, untracked) {
        Some(t) => Span::styled(pad(&t, w), Style::new().fg(theme::DIRTY)),
        None => Span::styled(pad("·", w), Style::new().fg(theme::FAINT)),
    }
}

/// `↑1` / `↓2` / `↑1 ↓2`, 둘 다 0 이면 `·`
fn sync_span(ahead: usize, behind: usize, w: usize) -> Span<'static> {
    let text = match (ahead, behind) {
        (0, 0) => return Span::styled(pad("·", w), Style::new().fg(theme::FAINT)),
        (a, 0) => format!("↑{a}"),
        (0, b) => format!("↓{b}"),
        (a, b) => format!("↑{a} ↓{b}"),
    };
    let color = if ahead > 0 {
        theme::UNPUSHED
    } else {
        theme::BEHIND
    };
    Span::styled(pad(&text, w), Style::new().fg(color))
}

/// Details 용 짧은 경로: 원 저장소와 같은 부모 폴더면 `../이름`, 아니면 `~` 줄인 경로
fn short_path(repo: &Path, wt: &Path) -> String {
    match (repo.parent(), wt.parent(), wt.file_name()) {
        (Some(a), Some(b), Some(name)) if a == b => format!("../{}", name.to_string_lossy()),
        _ => display_path(wt),
    }
}

fn branch_label(wt: &WorktreeInfo) -> String {
    if wt.branch.is_empty() {
        wt.name.clone()
    } else {
        wt.branch.clone()
    }
}

/// Details 패널의 Worktrees 섹션 줄들 (제목 제외). worktree 가 없으면 빈 목록.
pub fn detail_lines(r: &RepoInfo, width: usize) -> Vec<Line<'static>> {
    let branch_w = 18.min(width / 3);
    let mid_w = 10;
    let path_w = width.saturating_sub(branch_w + mid_w + 2);
    let mut out: Vec<Line<'static>> = r
        .worktrees
        .iter()
        .map(|wt| {
            let mid = if wt.missing {
                Span::styled(pad("! missing", mid_w), Style::new().fg(theme::UNPUSHED))
            } else {
                let changes = changes_text(wt.conflicted, wt.modified, wt.untracked);
                let mut parts: Vec<String> = changes.into_iter().collect();
                if wt.ahead > 0 {
                    parts.push(format!("↑{}", wt.ahead));
                }
                match parts.is_empty() {
                    true => Span::styled(pad("✓", mid_w), Style::new().fg(theme::CLEAN)),
                    false => {
                        let color = if wt.is_dirty() {
                            theme::DIRTY
                        } else {
                            theme::UNPUSHED
                        };
                        Span::styled(pad(&parts.join(" "), mid_w), Style::new().fg(color))
                    }
                }
            };
            Line::from(vec![
                Span::styled(
                    pad(&truncate(&branch_label(wt), branch_w), branch_w),
                    Style::new().fg(theme::BRANCH),
                ),
                Span::raw(" "),
                mid,
                Span::raw(" "),
                Span::styled(
                    truncate(&short_path(&r.path, &wt.path), path_w),
                    Style::new().fg(theme::DIM),
                ),
            ])
        })
        .collect();
    let gone = r.worktrees.iter().filter(|w| w.missing).count();
    if gone > 0 {
        let noun = if gone == 1 {
            "folder is"
        } else {
            "folders are"
        };
        out.push(Line::styled(
            truncate(
                &format!("{gone} worktree {noun} gone — prune with git"),
                width,
            ),
            Style::new().fg(theme::UNPUSHED),
        ));
    }
    out
}

fn gone_message(n: usize) -> String {
    let noun = if n == 1 { "folder is" } else { "folders are" };
    format!("{n} worktree {noun} gone — run git worktree prune to clean up")
}

fn scroll_start(selected: usize, visible: usize) -> usize {
    if visible == 0 {
        0
    } else {
        selected.saturating_sub(visible - 1)
    }
}

/// 상세 화면 Worktrees 탭: 메인 작업 트리 + linked worktree
pub fn draw_list(frame: &mut Frame, r: &RepoInfo, d: &DetailState, area: Rect) {
    let block = panel(&format!("Worktrees {}", r.worktrees.len() + 1), true)
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let width = inner.width as usize;
    let dim = Style::new().fg(theme::DIM);

    const BRANCH_W: usize = 24;
    const CHANGES_W: usize = 9;
    const SYNC_W: usize = 9;
    const STATE_W: usize = 16;
    let path_w = width.saturating_sub(2 + BRANCH_W + CHANGES_W + SYNC_W + STATE_W + 4);

    let mut lines = vec![Line::styled(
        format!(
            "  {} {} {} {} {}",
            pad("BRANCH", BRANCH_W),
            pad("CHANGES", CHANGES_W),
            pad("↑ / ↓", SYNC_W),
            pad("PATH", path_w),
            "STATE"
        ),
        dim,
    )];

    let main_row = Line::from(vec![
        Span::styled("* ", Style::new().fg(theme::ACCENT)),
        Span::styled(
            pad(&truncate(&r.branch, BRANCH_W), BRANCH_W),
            Style::new().fg(theme::BRANCH),
        ),
        Span::raw(" "),
        changes_span(r.conflicted, r.modified, r.untracked, CHANGES_W),
        Span::raw(" "),
        sync_span(r.ahead, r.behind, SYNC_W),
        Span::raw(" "),
        Span::styled(pad(&truncate(&display_path(&r.path), path_w), path_w), dim),
        Span::raw(" "),
        Span::styled("main", dim),
    ]);

    let mut rows = vec![main_row];
    for wt in &r.worktrees {
        let (changes, sync) = if wt.missing {
            let faint = Style::new().fg(theme::FAINT);
            (
                Span::styled(pad("·", CHANGES_W), faint),
                Span::styled(pad("·", SYNC_W), faint),
            )
        } else {
            (
                changes_span(wt.conflicted, wt.modified, wt.untracked, CHANGES_W),
                sync_span(wt.ahead, wt.behind, SYNC_W),
            )
        };
        let mut row = vec![
            Span::raw("  "),
            Span::styled(
                pad(&truncate(&branch_label(wt), BRANCH_W), BRANCH_W),
                Style::new().fg(theme::BRANCH),
            ),
            Span::raw(" "),
            changes,
            Span::raw(" "),
            sync,
            Span::raw(" "),
            Span::styled(pad(&truncate(&display_path(&wt.path), path_w), path_w), dim),
            Span::raw(" "),
            state_span(wt),
        ];
        if wt.locked {
            row.push(Span::styled(" locked", dim));
        }
        rows.push(Line::from(row));
    }

    let visible = (inner.height as usize).saturating_sub(3);
    let start = scroll_start(d.worktree_sel, visible);
    for (i, line) in rows.into_iter().enumerate().skip(start).take(visible) {
        lines.push(if i == d.worktree_sel {
            line.style(Style::new().bg(theme::SURFACE_SEL))
        } else {
            line
        });
    }

    lines.push(Line::raw(""));
    let gone = r.worktrees.iter().filter(|w| w.missing).count();
    if r.worktrees.is_empty() {
        lines.push(Line::styled("No linked worktrees.", dim));
    } else if gone > 0 {
        lines.push(Line::styled(
            truncate(&gone_message(gone), width),
            Style::new().fg(theme::UNPUSHED),
        ));
    } else {
        lines.push(Line::styled(
            truncate(
                "o editor · t shell · g lazygit · y copy path — on the selected worktree",
                width,
            ),
            dim,
        ));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn state_span(wt: &WorktreeInfo) -> Span<'static> {
    if wt.missing {
        Span::styled("! gone", Style::new().fg(theme::UNPUSHED))
    } else if wt.is_dirty() {
        Span::styled("✎ dirty", Style::new().fg(theme::DIRTY))
    } else if wt.ahead > 0 {
        Span::styled("↑ unpushed", Style::new().fg(theme::UNPUSHED))
    } else {
        Span::styled("✓ clean", Style::new().fg(theme::CLEAN))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_path_sibling_and_inside() {
        let repo = Path::new("/x/dev/keybar");
        assert_eq!(
            short_path(repo, Path::new("/x/dev/keybar-touchid")),
            "../keybar-touchid"
        );
        assert_eq!(
            short_path(repo, Path::new("/x/dev/keybar/.claude/worktrees/a")),
            "/x/dev/keybar/.claude/worktrees/a"
        );
    }

    #[test]
    fn badge_flags_attention() {
        let mut r = RepoInfo::default();
        assert_eq!(badge(&r).content, "·");
        r.worktrees.push(WorktreeInfo::default());
        assert_eq!(badge(&r).content, "⎇1");
        r.worktrees.push(WorktreeInfo {
            missing: true,
            ..Default::default()
        });
        assert_eq!(badge(&r).content, "⎇2!");
    }
}
