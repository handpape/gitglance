//! 화면 2 — 저장소 상세 (DESIGN.md 4장).

use ratatui::{
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Padding, Paragraph, Tabs},
    Frame,
};
use unicode_width::UnicodeWidthStr;

use super::{
    theme,
    widgets::{age, key_hints, pad, panel, truncate},
};
use crate::{
    app::{App, DetailState, DetailTab, Panel},
    scan::{
        detail::{DiffLine, DiffLineKind},
        repo::{BranchInfo, FileChange, RepoInfo},
        status::current_branch_unpublished,
    },
};

const KEYS: [(&str, &str); 8] = [
    ("⇥", "switch panel"),
    ("space", "stage / unstage"),
    ("x", "discard"),
    ("c", "commit"),
    ("p", "push"),
    ("d", "delete merged"),
    ("g", "open lazygit"),
    ("esc", "back"),
];

/// 오래 안 올린 커밋 경고 기준 (SPEC: 3시간)
const WAITING_SECS: i64 = 3 * 3600;

pub fn draw(frame: &mut Frame, app: &App) {
    let (Some(d), Some(r)) = (app.detail.as_ref(), app.detail_repo()) else {
        return;
    };
    let [header, tabs, body, not_pushed, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(6),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    draw_header(frame, r, header);
    draw_tabs(frame, d, tabs);
    match d.tab {
        DetailTab::Changes => draw_changes(frame, r, d, body),
        DetailTab::Branches => draw_branch_list(frame, r, d, body),
        DetailTab::Commits => draw_commit_list(frame, app, r, d, body),
        DetailTab::Stash => draw_stash(frame, app, d, body),
        DetailTab::Worktrees => super::worktrees::draw_list(frame, r, d, body),
    }
    draw_not_pushed(frame, app, r, not_pushed);
    frame.render_widget(key_hints(&KEYS, keys.width), keys);
}

fn draw_header(frame: &mut Frame, r: &RepoInfo, area: Rect) {
    let dim = Style::new().fg(theme::DIM);
    let mut left = vec![
        Span::raw(" "),
        Span::styled(
            " gitglance ",
            Style::new()
                .fg(theme::BG)
                .bg(theme::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("  ›  ", dim),
        Span::styled(
            r.name.clone(),
            Style::new()
                .fg(theme::TEXT_STRONG)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(r.branch.clone(), Style::new().fg(theme::BRANCH)),
        Span::raw("  "),
    ];
    match &r.upstream {
        Some(up) => {
            let ahead = if r.ahead > 0 {
                Style::new().fg(theme::UNPUSHED)
            } else {
                dim
            };
            left.push(Span::styled(format!("↑{}", r.ahead), ahead));
            left.push(Span::styled(format!("  ↓{} · {up}", r.behind), dim));
        }
        None if current_branch_unpublished(r) => {
            left.push(Span::styled(
                "⊘ no upstream",
                Style::new().fg(theme::UNPUSHED),
            ));
        }
        None => left.push(Span::styled("(local)", dim)),
    }
    frame.render_widget(Line::from(left), area);

    let mut right = Vec::new();
    let changes = r.staged.len() + r.unstaged.len();
    if changes > 0 {
        right.push(Span::styled(
            format!("✎ {changes} changes"),
            Style::new().fg(theme::DIRTY),
        ));
    }
    if r.stash_count > 0 {
        right.push(Span::raw("  "));
        right.push(Span::styled(
            format!("≡ {} stash", r.stash_count),
            Style::new().fg(theme::BRANCH),
        ));
    }
    right.push(Span::raw(" "));
    frame.render_widget(Line::from(right).alignment(Alignment::Right), area);
}

fn draw_tabs(frame: &mut Frame, d: &DetailState, area: Rect) {
    let selected = DetailTab::ALL.iter().position(|t| *t == d.tab).unwrap_or(0);
    let tabs = Tabs::new(DetailTab::ALL.map(DetailTab::title))
        .select(selected)
        .style(Style::new().fg(theme::TEXT))
        .highlight_style(
            Style::new()
                .fg(theme::ACCENT)
                .bg(theme::SURFACE_SEL)
                .add_modifier(Modifier::BOLD),
        )
        .divider(" ")
        .padding("  ", "  ");
    frame.render_widget(tabs, area);
}

/// 선택 줄이 보이게 하는 스크롤 시작 위치
fn scroll_start(selected: usize, visible: usize) -> usize {
    if visible == 0 {
        0
    } else {
        selected.saturating_sub(visible - 1)
    }
}

fn draw_changes(frame: &mut Frame, r: &RepoInfo, d: &DetailState, area: Rect) {
    let [left, _, diff] = Layout::horizontal([
        Constraint::Length(40),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);

    // 목록 높이: 내용 + 테두리, Branches 에 최소 5줄은 남긴다
    let budget = left.height.saturating_sub(5) as usize;
    let mut un = r.unstaged.len().max(1);
    let mut st = r.staged.len().max(1);
    while un + st + 4 > budget && (un > 1 || st > 1) {
        if un >= st {
            un -= 1;
        } else {
            st -= 1;
        }
    }
    let [un_area, st_area, br_area] = Layout::vertical([
        Constraint::Length(un as u16 + 2),
        Constraint::Length(st as u16 + 2),
        Constraint::Fill(1),
    ])
    .areas(left);

    draw_file_list(
        frame,
        d,
        Panel::Unstaged,
        &r.unstaged,
        d.unstaged_sel,
        un_area,
    );
    draw_file_list(frame, d, Panel::Staged, &r.staged, d.staged_sel, st_area);
    draw_branches_panel(frame, r, d, br_area);
    draw_diff(frame, r, d, diff);
}

fn draw_file_list(
    frame: &mut Frame,
    d: &DetailState,
    which: Panel,
    files: &[FileChange],
    sel: usize,
    area: Rect,
) {
    let staged = which == Panel::Staged;
    let name = if staged { "Staged" } else { "Unstaged" };
    let title = format!("{name} {}", files.len());
    let focused = d.focus == which;
    let block = panel(&title, focused);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if files.is_empty() {
        frame.render_widget(
            Span::styled(" nothing", Style::new().fg(theme::FAINT)),
            inner,
        );
        return;
    }
    let width = inner.width as usize;
    let start = scroll_start(sel, inner.height as usize);
    let lines: Vec<Line> = files
        .iter()
        .enumerate()
        .skip(start)
        .take(inner.height as usize)
        .map(|(i, f)| {
            let is_sel = i == sel && d.file_panel == which;
            file_row(f, staged, is_sel, focused, width)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

/// `▶ M  src/vault.rs            +4 -1`
fn file_row(
    f: &FileChange,
    staged: bool,
    selected: bool,
    focused: bool,
    width: usize,
) -> Line<'static> {
    let (code, code_color) = match f.code.as_str() {
        "??" => ("?".to_string(), theme::DIM),
        "U" => ("U".to_string(), theme::DELETE),
        c if staged => (c.to_string(), theme::CLEAN),
        c => (c.to_string(), theme::DIRTY),
    };
    let mut counts: Vec<Span> = Vec::new();
    if f.code == "??" {
        counts.push(Span::styled("new", Style::new().fg(theme::DIM)));
    } else if let (Some(a), Some(dl)) = (f.additions, f.deletions) {
        counts.push(Span::styled(format!("+{a}"), Style::new().fg(theme::CLEAN)));
        counts.push(Span::raw(" "));
        counts.push(Span::styled(
            format!("-{dl}"),
            Style::new().fg(theme::DELETE),
        ));
    }
    let counts_w: usize = counts.iter().map(|s| s.content.width()).sum();
    // 마커 2 + 코드 3 + 경로 + 공백 1 + 수치
    let path_w = width.saturating_sub(5 + 1 + counts_w);
    let marker = if selected && focused { "▶ " } else { "  " };
    let path_style = if selected && focused {
        Style::new().fg(theme::TEXT).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(theme::TEXT)
    };
    let mut spans = vec![
        Span::styled(marker, Style::new().fg(theme::ACCENT)),
        Span::styled(format!("{code:<3}"), Style::new().fg(code_color)),
        Span::styled(pad(&f.path, path_w), path_style),
        Span::raw(" "),
    ];
    spans.extend(counts);
    let line = Line::from(spans);
    if selected {
        line.style(Style::new().bg(theme::SURFACE_SEL))
    } else {
        line
    }
}

/// main/master/현재 브랜치를 뺀 병합된 브랜치 수
fn deletable_count(r: &RepoInfo) -> usize {
    r.branches
        .iter()
        .filter(|b| b.merged && !b.is_head && b.name != "main" && b.name != "master")
        .count()
}

/// 브랜치 오른쪽 상태: `↑2`, `⊘ no up`, `merged`
fn branch_badge(r: &RepoInfo, b: &BranchInfo) -> Span<'static> {
    if b.merged && !b.is_head {
        Span::styled("merged", Style::new().fg(theme::CLEAN))
    } else if b.upstream.is_none() && r.has_remote {
        Span::styled("⊘ no up", Style::new().fg(theme::UNPUSHED))
    } else if b.ahead > 0 {
        Span::styled(format!("↑{}", b.ahead), Style::new().fg(theme::UNPUSHED))
    } else if b.behind > 0 {
        Span::styled(format!("↓{}", b.behind), Style::new().fg(theme::BEHIND))
    } else {
        Span::raw("")
    }
}

fn branch_row(r: &RepoInfo, b: &BranchInfo, width: usize, selected: bool) -> Line<'static> {
    let badge = branch_badge(r, b);
    let name_w = width.saturating_sub(2 + 1 + badge.content.width());
    let line = Line::from(vec![
        Span::styled(
            if b.is_head { "* " } else { "  " },
            Style::new().fg(theme::ACCENT),
        ),
        Span::styled(pad(&b.name, name_w), Style::new().fg(theme::BRANCH)),
        Span::raw(" "),
        badge,
    ]);
    if selected {
        line.style(Style::new().bg(theme::SURFACE_SEL))
    } else {
        line
    }
}

fn draw_branches_panel(frame: &mut Frame, r: &RepoInfo, d: &DetailState, area: Rect) {
    let focused = d.focus == Panel::Branches;
    let block = panel("Branches", focused).padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let width = inner.width as usize;
    let deletable = deletable_count(r);
    let footer = usize::from(deletable > 0) * 2;
    let rows = (inner.height as usize).saturating_sub(footer);
    let start = scroll_start(d.branch_sel, rows);
    let mut lines: Vec<Line> = r
        .branches
        .iter()
        .enumerate()
        .skip(start)
        .take(rows)
        .map(|(i, b)| branch_row(r, b, width, focused && i == d.branch_sel))
        .collect();
    if deletable > 0 {
        lines.push(Line::raw(""));
        let noun = if deletable == 1 { "branch" } else { "branches" };
        lines.push(Line::styled(
            format!("{deletable} merged {noun} can be deleted"),
            Style::new().fg(theme::DIM),
        ));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn diff_line(l: &DiffLine, width: usize) -> Line<'static> {
    let num = |n: Option<u32>| n.map_or_else(|| "    ".to_string(), |n| format!("{n:>4}"));
    let (gutter, sign, gutter_color, style) = match l.kind {
        DiffLineKind::Hunk => {
            let text = pad(&l.text, width);
            return Line::styled(text, Style::new().fg(theme::BEHIND).bg(theme::HUNK_BG));
        }
        DiffLineKind::Meta => {
            return Line::styled(
                l.text.clone(),
                Style::new().fg(theme::DIM).add_modifier(Modifier::ITALIC),
            );
        }
        DiffLineKind::Add => (
            num(l.new_no),
            "+",
            theme::ADD_GUTTER,
            Style::new().fg(theme::CLEAN).bg(theme::ADD_BG),
        ),
        DiffLineKind::Del => (
            num(l.old_no),
            "-",
            theme::DEL_GUTTER,
            Style::new().fg(theme::DELETE).bg(theme::DEL_BG),
        ),
        DiffLineKind::Context => (
            num(l.new_no),
            " ",
            theme::FAINT,
            Style::new().fg(theme::DIM),
        ),
    };
    // 줄 번호 4칸 + 공백 + 기호 + 공백
    let text = pad(&l.text.replace('\t', "    "), width.saturating_sub(7));
    Line::from(vec![
        Span::styled(format!("{gutter} {sign} "), style.fg(gutter_color)),
        Span::styled(text, style),
    ])
}

fn draw_diff(frame: &mut Frame, r: &RepoInfo, d: &DetailState, area: Rect) {
    let focused = d.focus == Panel::Diff;
    let current = match d.file_panel {
        Panel::Staged => r.staged.get(d.staged_sel),
        _ => r.unstaged.get(d.unstaged_sel),
    };
    let title = match current {
        Some(f) => format!(
            "Diff · {}",
            truncate(&f.path, area.width.saturating_sub(20) as usize)
        ),
        None => "Diff".to_string(),
    };
    let mut block = panel(&title, focused);
    if let Some((a, dl)) = current.and_then(|f| f.additions.zip(f.deletions)) {
        block = block.title_top(
            Line::from(Span::styled(
                format!(" +{a} −{dl} "),
                Style::new().fg(theme::DIM),
            ))
            .right_aligned(),
        );
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let lines: Vec<Line> = match (current, &d.diff) {
        (None, _) => vec![Line::styled(
            " ✓ working tree clean",
            Style::new().fg(theme::CLEAN),
        )],
        (Some(f), Some(v)) if v.file == f.path => v
            .lines
            .iter()
            .skip(d.diff_scroll)
            .take(inner.height as usize)
            .map(|l| diff_line(l, inner.width as usize))
            .collect(),
        (Some(_), _) => vec![Line::styled(" loading…", Style::new().fg(theme::DIM))],
    };
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Branches 탭: 이름 · upstream · 앞/뒤 · 병합 여부
fn draw_branch_list(frame: &mut Frame, r: &RepoInfo, d: &DetailState, area: Rect) {
    let block =
        panel(&format!("Branches {}", r.branches.len()), true).padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let width = inner.width as usize;
    let dim = Style::new().fg(theme::DIM);
    let mut lines = vec![Line::styled(
        format!(
            "  {:<32} {:<32} {:<10} {}",
            "BRANCH", "UPSTREAM", "↑ / ↓", "STATE"
        ),
        dim,
    )];
    let rows = (inner.height as usize).saturating_sub(3);
    let start = scroll_start(d.branch_sel, rows);
    for (i, b) in r.branches.iter().enumerate().skip(start).take(rows) {
        let upstream = match &b.upstream {
            Some(u) => Span::styled(pad(u, 32), dim),
            None if r.has_remote => {
                Span::styled(pad("⊘ none", 32), Style::new().fg(theme::UNPUSHED))
            }
            None => Span::styled(pad("(local)", 32), dim),
        };
        let sync = if b.ahead + b.behind > 0 {
            let color = if b.ahead > 0 {
                theme::UNPUSHED
            } else {
                theme::BEHIND
            };
            Span::styled(
                pad(&format!("↑{} ↓{}", b.ahead, b.behind), 10),
                Style::new().fg(color),
            )
        } else {
            Span::styled(pad("·", 10), Style::new().fg(theme::FAINT))
        };
        let state = if b.is_head {
            Span::styled("current", Style::new().fg(theme::ACCENT))
        } else if b.merged {
            Span::styled("merged", Style::new().fg(theme::CLEAN))
        } else {
            Span::raw("")
        };
        let line = Line::from(vec![
            Span::styled(
                if b.is_head { "* " } else { "  " },
                Style::new().fg(theme::ACCENT),
            ),
            Span::styled(pad(&b.name, 32), Style::new().fg(theme::BRANCH)),
            Span::raw(" "),
            upstream,
            Span::raw(" "),
            sync,
            Span::raw(" "),
            state,
        ]);
        lines.push(if i == d.branch_sel {
            line.style(Style::new().bg(theme::SURFACE_SEL))
        } else {
            line
        });
    }
    let deletable = deletable_count(r);
    if deletable > 0 {
        lines.push(Line::raw(""));
        let noun = if deletable == 1 { "branch" } else { "branches" };
        lines.push(Line::styled(
            truncate(
                &format!("{deletable} merged {noun} can be deleted — press d"),
                width,
            ),
            dim,
        ));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

fn commit_line(
    app: &App,
    id: &str,
    summary: &str,
    time: i64,
    files: usize,
    width: usize,
) -> Line<'static> {
    let right = format!(
        "{files} file{} · {} ago",
        if files == 1 { "" } else { "s" },
        age(app.now, time)
    );
    let summary_w = width.saturating_sub(7 + 2 + 2 + right.width());
    Line::from(vec![
        Span::styled(format!("{id}  "), Style::new().fg(theme::DIRTY)),
        Span::styled(pad(summary, summary_w), Style::new().fg(theme::TEXT)),
        Span::raw("  "),
        Span::styled(right, Style::new().fg(theme::DIM)),
    ])
}

/// Commits 탭: 최근 커밋, 안 올린 것은 ↑ 표시
fn draw_commit_list(frame: &mut Frame, app: &App, r: &RepoInfo, d: &DetailState, area: Rect) {
    let title = match &d.history {
        Some(h) => format!("Commits {}", h.len()),
        None => "Commits".into(),
    };
    let block = panel(&title, true).padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(history) = &d.history else {
        frame.render_widget(Span::styled("loading…", Style::new().fg(theme::DIM)), inner);
        return;
    };
    if history.is_empty() {
        frame.render_widget(
            Span::styled("no commits yet", Style::new().fg(theme::DIM)),
            inner,
        );
        return;
    }
    let width = inner.width as usize;
    let rows = inner.height as usize;
    let start = scroll_start(d.commit_sel, rows);
    let lines: Vec<Line> = history
        .iter()
        .enumerate()
        .skip(start)
        .take(rows)
        .map(|(i, c)| {
            let unpushed = r.unpushed_commits.iter().any(|u| u.id == c.id);
            let mut line = commit_line(app, &c.id, &c.summary, c.time, c.files_changed, width - 2);
            line.spans.insert(
                0,
                if unpushed {
                    Span::styled("↑ ", Style::new().fg(theme::UNPUSHED))
                } else {
                    Span::raw("  ")
                },
            );
            if i == d.commit_sel {
                line.style(Style::new().bg(theme::SURFACE_SEL))
            } else {
                line
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

/// Stash 탭: 왼쪽 목록, 오른쪽 선택한 stash 의 diff
fn draw_stash(frame: &mut Frame, app: &App, d: &DetailState, area: Rect) {
    let [list_area, _, diff_area] = Layout::horizontal([
        Constraint::Length(56),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    let title = match &d.stashes {
        Some(v) => format!("Stash {}", v.len()),
        None => "Stash".into(),
    };
    let block = panel(&title, true).padding(Padding::horizontal(1));
    let inner = block.inner(list_area);
    frame.render_widget(block, list_area);
    let diff_block = panel("Stash diff", false);
    let diff_inner = diff_block.inner(diff_area);
    frame.render_widget(diff_block, diff_area);

    let Some(stashes) = &d.stashes else {
        frame.render_widget(Span::styled("loading…", Style::new().fg(theme::DIM)), inner);
        return;
    };
    if stashes.is_empty() {
        frame.render_widget(Span::styled("empty", Style::new().fg(theme::DIM)), inner);
        return;
    }
    let width = inner.width as usize;
    let lines: Vec<Line> = stashes
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let label = format!("stash@{{{}}}", e.index);
            let when = age(app.now, e.time);
            let msg_w = width.saturating_sub(label.width() + 2 + 2 + when.width());
            let line = Line::from(vec![
                Span::styled(format!("{label}  "), Style::new().fg(theme::BRANCH)),
                Span::styled(pad(&e.message, msg_w), Style::new().fg(theme::TEXT)),
                Span::raw("  "),
                Span::styled(when, Style::new().fg(theme::DIM)),
            ]);
            if i == d.stash_sel {
                line.style(Style::new().bg(theme::SURFACE_SEL))
            } else {
                line
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);

    let selected = stashes.get(d.stash_sel).map(|e| e.index);
    let diff: Vec<Line> = match &d.stash_diff {
        Some((i, v)) if Some(*i) == selected => v
            .iter()
            .take(diff_inner.height as usize)
            .map(|l| diff_line(l, diff_inner.width as usize))
            .collect(),
        _ => vec![Line::styled(" loading…", Style::new().fg(theme::DIM))],
    };
    frame.render_widget(Paragraph::new(diff), diff_inner);
}

fn draw_not_pushed(frame: &mut Frame, app: &App, r: &RepoInfo, area: Rect) {
    let commits = &r.unpushed_commits;
    let block =
        panel(&format!("Not pushed {}", commits.len()), false).padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if commits.is_empty() {
        frame.render_widget(
            Span::styled("nothing to push", Style::new().fg(theme::DIM)),
            inner,
        );
        return;
    }
    let width = inner.width as usize;
    let oldest = commits.iter().map(|c| c.time).min().unwrap_or(app.now);
    let warn = app.now - oldest >= WAITING_SECS;
    let rows = (inner.height as usize).saturating_sub(usize::from(warn));
    let mut lines: Vec<Line> = commits
        .iter()
        .take(rows)
        .map(|c| commit_line(app, &c.id, &c.summary, c.time, c.files_changed, width))
        .collect();
    if warn {
        let target = r
            .upstream
            .clone()
            .unwrap_or_else(|| format!("origin/{} (new)", r.branch));
        let n = commits.len();
        lines.push(Line::styled(
            format!(
                "{n} commit{} waiting 3h+ · press p to push to {target}",
                if n == 1 { "" } else { "s" }
            ),
            Style::new().fg(theme::UNPUSHED),
        ));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}
