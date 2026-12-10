//! 화면 1 — 대시보드 (DESIGN.md 3장).

use ratatui::{
    layout::{Alignment, Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{
        Cell, Padding, Paragraph, Row, Scrollbar, ScrollbarOrientation, ScrollbarState, Table,
        TableState,
    },
    Frame,
};

use super::{
    theme,
    widgets::{age, key_hints, pad, panel, section_header, sparkline, truncate},
};
use crate::{
    app::{App, Tab},
    scan::{
        display_path,
        repo::{FileChange, RepoInfo},
        status::current_branch_unpublished,
    },
};

use super::worktrees;

const KEYS: [(&str, &str); 11] = [
    ("↑↓", "move"),
    ("⏎", "open"),
    ("f", "fetch all"),
    ("P", "push unpushed"),
    ("F", "pull behind"),
    ("o", "open in editor"),
    ("/", "filter"),
    ("1-4", "tabs"),
    ("s", "sort"),
    ("?", "help"),
    ("q", "quit"),
];

pub fn draw(frame: &mut Frame, app: &App) {
    let [header, _gap, body, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    // 좁은 화면 (DESIGN 7장)
    let area = frame.area();
    let show_details = area.width >= 140;
    let show_log = area.height >= 30;
    let compact = area.width < 110;

    let left = if show_details {
        let [left, _, details] = Layout::horizontal([
            Constraint::Fill(7),
            Constraint::Length(1),
            Constraint::Fill(4),
        ])
        .areas(body);
        draw_details(frame, app, details);
        left
    } else {
        body
    };
    let repos = if show_log {
        let [repos, log] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(6)]).areas(left);
        draw_log(frame, app, log);
        repos
    } else {
        left
    };

    draw_header(frame, app, header);
    draw_table(frame, app, repos, compact);
    draw_keys(frame, app, keys);
}

fn seconds_ago(secs: i64) -> String {
    if secs < 60 {
        format!("{}s", secs.max(0))
    } else {
        age(secs, 0)
    }
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect) {
    let mut info = format!("{} repos", app.repos.len());
    if let Some((done, total)) = app.fetching {
        info.push_str(&format!(" · fetching… {done}/{total}"));
    } else if let Some((done, total)) = app.scanning {
        info.push_str(&format!(" · scanning… {done}/{total}"));
    } else if let Some(t) = app.last_scan {
        info.push_str(&format!(" · scanned {} ago", seconds_ago(app.now - t)));
    }
    if app.auto_fetch_minutes > 0 {
        info.push_str(&format!(" · auto-fetch {}m", app.auto_fetch_minutes));
    }
    let mut left = vec![
        Span::raw(" "),
        Span::styled(
            " gitglance ",
            Style::new().fg(theme::BG).bg(theme::ACCENT).bold(),
        ),
        Span::raw("  "),
        Span::styled(app.root_label.clone(), Style::new().fg(theme::TEXT)),
        Span::raw("  "),
        Span::styled(info, Style::new().fg(theme::DIM)),
    ];
    if !app.filter.is_empty() {
        left.push(Span::raw("  "));
        left.push(Span::styled(
            format!("filter: {} ×", app.filter),
            Style::new().fg(theme::ACCENT),
        ));
    }
    frame.render_widget(Line::from(left), area);

    let mut tabs = Vec::new();
    for (i, tab) in Tab::ALL.into_iter().enumerate() {
        if i > 0 {
            tabs.push(Span::raw("  "));
        }
        let label = format!(" {} {} {} ", tab.number(), tab.name(), app.tab_count(tab));
        let style = if tab == app.tab {
            Style::new().fg(theme::BG).bg(theme::ACCENT).bold()
        } else {
            Style::new().fg(theme::TEXT)
        };
        tabs.push(Span::styled(label, style));
    }
    tabs.push(Span::raw(" "));
    frame.render_widget(Line::from(tabs).alignment(Alignment::Right), area);
}

/// CHANGES 칸: `!2 ~3 ?1`
fn changes_text(r: &RepoInfo) -> Option<String> {
    let mut parts = Vec::new();
    if r.conflicted > 0 {
        parts.push(format!("!{}", r.conflicted));
    }
    if r.modified > 0 {
        parts.push(format!("~{}", r.modified));
    }
    if r.untracked > 0 {
        parts.push(format!("?{}", r.untracked));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn faint_dot() -> Span<'static> {
    Span::styled("·", Style::new().fg(theme::FAINT))
}

fn table_row<'a>(app: &App, r: &'a RepoInfo, selected: bool, compact: bool) -> Row<'a> {
    let branch_w = if compact { 14 } else { 18 };
    let name_style = if selected {
        Style::new().fg(theme::TEXT).bold()
    } else {
        Style::new().fg(theme::TEXT)
    };
    let marker = if selected { "▶" } else { "" };

    let branch = if r.has_remote {
        Line::from(Span::styled(
            truncate(&r.branch, branch_w),
            Style::new().fg(theme::BRANCH),
        ))
    } else {
        Line::from(vec![
            Span::styled(
                truncate(&r.branch, branch_w - 8),
                Style::new().fg(theme::BRANCH),
            ),
            Span::styled(" (local)", Style::new().fg(theme::DIM)),
        ])
    };

    let changes = match changes_text(r) {
        Some(t) => Span::styled(t, Style::new().fg(theme::DIRTY)),
        None => faint_dot(),
    };

    let sync = if current_branch_unpublished(r) {
        Span::styled("⊘ no up", Style::new().fg(theme::UNPUSHED))
    } else if r.ahead > 0 || r.behind > 0 {
        let color = if r.ahead > 0 {
            theme::UNPUSHED
        } else {
            theme::BEHIND
        };
        Span::styled(
            format!("↑{} ↓{}", r.ahead, r.behind),
            Style::new().fg(color),
        )
    } else {
        faint_dot()
    };

    let stash = if r.stash_count > 0 {
        Span::styled(
            format!("≡{}", r.stash_count),
            Style::new().fg(theme::BRANCH),
        )
    } else {
        faint_dot()
    };

    let last = match r.last_activity {
        Some(t) => {
            let color = if app.is_stale(r) {
                theme::UNPUSHED
            } else {
                theme::TEXT
            };
            Span::styled(age(app.now, t), Style::new().fg(color))
        }
        None => faint_dot(),
    };

    let status = app.status_of(r);
    let mut cells = vec![
        Cell::from(Span::styled(marker, Style::new().fg(theme::ACCENT))),
        Cell::from(Span::styled(truncate(&r.name, 24), name_style)),
        Cell::from(branch),
        Cell::from(changes),
        Cell::from(sync),
        Cell::from(stash),
        Cell::from(worktrees::badge(r)),
        Cell::from(last),
        Cell::from(Span::styled(
            status.label(),
            Style::new().fg(theme::status_color(status)),
        )),
    ];
    if compact {
        cells.drain(5..7); // STASH, WT
    }
    Row::new(cells)
}

fn draw_table(frame: &mut Frame, app: &App, area: Rect, compact: bool) {
    let block = panel("Repositories", true).title_top(
        Line::from(Span::styled(
            format!(" sort: {} ▾ ", app.sort.label()),
            Style::new().fg(theme::DIM),
        ))
        .right_aligned(),
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let visible = app.visible();
    let selected = app.selected_row();
    let mut titles = vec![
        "",
        "REPO",
        "BRANCH",
        "CHANGES",
        "↑ / ↓",
        "STASH",
        "WT",
        "LAST",
        "STATUS",
    ];
    let mut widths = vec![
        Constraint::Length(2),
        Constraint::Length(24),
        Constraint::Length(if compact { 14 } else { 18 }),
        Constraint::Length(10),
        Constraint::Length(11),
        Constraint::Length(6),
        Constraint::Length(worktrees::WT_WIDTH),
        Constraint::Length(6),
        Constraint::Fill(1),
    ];
    if compact {
        titles.drain(5..7);
        widths.drain(5..7);
    }
    let header = Row::new(titles.into_iter().map(Cell::from))
        .style(Style::new().fg(theme::DIM))
        .bottom_margin(1);
    let rows: Vec<Row> = visible
        .iter()
        .enumerate()
        .map(|(row, &i)| table_row(app, &app.repos[i], Some(row) == selected, compact))
        .collect();
    let table = Table::new(rows, widths)
        .header(header)
        .row_highlight_style(Style::new().bg(theme::SURFACE_SEL));
    let mut state = TableState::default().with_selected(selected);
    frame.render_stateful_widget(table, inner, &mut state);

    // 헤더 아래 구분선 (bottom_margin 자리)
    if inner.height > 1 {
        let rule = Rect {
            y: inner.y + 1,
            height: 1,
            ..inner
        };
        frame.render_widget(
            Span::styled(
                "─".repeat(inner.width as usize),
                Style::new().fg(theme::BORDER),
            ),
            rule,
        );
    }

    if visible.is_empty() && inner.height > 2 {
        let msg = Rect {
            y: inner.y + 2,
            height: 1,
            ..inner
        };
        frame.render_widget(
            Span::styled(
                "  No repositories match this filter.",
                Style::new().fg(theme::DIM),
            ),
            msg,
        );
    }

    let body_rows = inner.height.saturating_sub(2) as usize;
    if visible.len() > body_rows {
        let mut sb = ScrollbarState::new(visible.len()).position(selected.unwrap_or(0));
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .style(Style::new().fg(theme::BORDER))
                .thumb_style(Style::new().fg(theme::ACCENT)),
            area.inner(ratatui::layout::Margin {
                horizontal: 0,
                vertical: 1,
            }),
            &mut sb,
        );
    }
}

fn draw_log(frame: &mut Frame, app: &App, area: Rect) {
    let block = panel("Log", false).padding(Padding::horizontal(1));
    let inner = block.inner(area);
    let lines: Vec<Line> = app
        .log
        .iter()
        .take(inner.height as usize)
        .map(|e| {
            Line::from(vec![
                Span::styled(e.time.clone(), Style::new().fg(theme::FAINT)),
                Span::raw("  "),
                Span::styled(e.repo.clone(), Style::new().fg(theme::TEXT)),
                Span::raw("  "),
                Span::styled(e.message.clone(), Style::new().fg(theme::log_color(e.kind))),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines).block(block), area);
}

/// Details 패널 섹션: 제목 + 항목 줄 (또는 비었을 때 한 줄)
struct Section {
    title: String,
    items: Vec<Line<'static>>,
    empty: Line<'static>,
}

impl Section {
    fn lines(&self, max_items: usize, width: usize) -> Vec<Line<'static>> {
        let mut out = vec![section_header(self.title.clone(), width)];
        if self.items.is_empty() {
            out.push(self.empty.clone());
        } else if self.items.len() <= max_items {
            out.extend(self.items.iter().cloned());
        } else {
            let shown = max_items.saturating_sub(1);
            out.extend(self.items.iter().take(shown).cloned());
            out.push(Line::styled(
                format!("… {} more", self.items.len() - shown),
                Style::new().fg(theme::DIM),
            ));
        }
        out
    }

    fn natural(&self) -> usize {
        self.items.len().max(1)
    }
}

/// 대시보드 Details 에서 보여줄 변경 파일 순서: unstaged(추적) → staged → untracked
fn change_list(r: &RepoInfo) -> Vec<&FileChange> {
    let tracked = r.unstaged.iter().filter(|f| f.code != "??");
    let untracked = r.unstaged.iter().filter(|f| f.code == "??");
    tracked.chain(r.staged.iter()).chain(untracked).collect()
}

fn label(text: &str) -> Span<'static> {
    Span::styled(format!("{text:<10}"), Style::new().fg(theme::DIM))
}

fn draw_details(frame: &mut Frame, app: &App, area: Rect) {
    let block = panel("Details", false).padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(r) = app.selected_repo() else {
        return;
    };
    let width = inner.width as usize;

    let mut lines = vec![
        Line::styled(r.name.clone(), Style::new().fg(theme::TEXT_STRONG).bold()),
        Line::styled(display_path(&r.path), Style::new().fg(theme::DIM)),
        Line::raw(""),
        Line::from(vec![
            label("branch"),
            Span::styled(r.branch.clone(), Style::new().fg(theme::BRANCH)),
        ]),
    ];

    let upstream = match &r.upstream {
        Some(u) => Span::styled(
            format!("{u}  ↑{} ↓{}", r.ahead, r.behind),
            Style::new().fg(theme::TEXT),
        ),
        None if !r.has_remote => Span::styled("(local) no remote", Style::new().fg(theme::DIM)),
        None => Span::styled("⊘ none — never pushed", Style::new().fg(theme::UNPUSHED)),
    };
    lines.push(Line::from(vec![label("upstream"), upstream]));
    let last = r
        .last_commit
        .as_ref()
        .map(|c| c.summary.clone())
        .unwrap_or_else(|| "—".into());
    lines.push(Line::from(vec![
        label("last"),
        Span::styled(
            truncate(&last, width.saturating_sub(10)),
            Style::new().fg(theme::TEXT),
        ),
    ]));
    let spark = r
        .activity_14d
        .as_deref()
        .map(sparkline)
        .unwrap_or_else(|| "·".into());
    lines.push(Line::from(vec![
        label("14d"),
        Span::styled(spark, Style::new().fg(theme::ACCENT)),
    ]));

    let files = change_list(r);
    let changes = Section {
        title: if files.is_empty() {
            "Changes".into()
        } else {
            format!("Changes ({})", files.len())
        },
        items: files
            .iter()
            .map(|f| {
                let color = if f.code == "??" {
                    theme::DIM
                } else {
                    theme::DIRTY
                };
                Line::from(vec![
                    Span::styled(format!("{:<4}", f.code), Style::new().fg(color)),
                    Span::styled(
                        truncate(&f.path, width.saturating_sub(4)),
                        Style::new().fg(theme::TEXT),
                    ),
                ])
            })
            .collect(),
        empty: Line::styled("✓ working tree clean", Style::new().fg(theme::CLEAN)),
    };

    let commits = &r.unpushed_commits;
    let not_pushed = Section {
        title: if commits.is_empty() {
            "Not pushed".into()
        } else {
            format!("Not pushed ({})", commits.len())
        },
        items: commits
            .iter()
            .map(|c| {
                let when = age(app.now, c.time);
                let msg_w = width.saturating_sub(9 + when.len() + 2);
                Line::from(vec![
                    Span::styled(format!("{}  ", c.id), Style::new().fg(theme::DIRTY)),
                    Span::styled(pad(&c.summary, msg_w), Style::new().fg(theme::TEXT)),
                    Span::raw("  "),
                    Span::styled(when, Style::new().fg(theme::DIM)),
                ])
            })
            .collect(),
        empty: Line::styled("nothing to push", Style::new().fg(theme::DIM)),
    };

    let stash = Section {
        title: "Stash".into(),
        items: match r.stash_count {
            0 => vec![],
            n => vec![Line::styled(
                format!(
                    "{n} stash {} — press z to view",
                    if n == 1 { "entry" } else { "entries" }
                ),
                Style::new().fg(theme::BRANCH),
            )],
        },
        empty: Line::styled("empty", Style::new().fg(theme::DIM)),
    };

    // linked worktree 가 있을 때만 Worktrees 섹션을 그린다
    let mut sections = vec![changes, not_pushed, stash];
    if !r.worktrees.is_empty() {
        sections.push(Section {
            title: format!("Worktrees ({})", r.worktrees.len()),
            items: worktrees::detail_lines(r, width),
            empty: Line::raw(""),
        });
    }

    // 높이가 모자라면 항목이 가장 많은 섹션부터 줄인다 (… N more).
    let fixed = lines.len() + sections.len() * 2; // 섹션마다 빈 줄 + 제목
    let budget = (inner.height as usize).saturating_sub(fixed);
    let mut alloc: Vec<usize> = sections.iter().map(Section::natural).collect();
    while alloc.iter().sum::<usize>() > budget {
        let (i, &max) = alloc
            .iter()
            .enumerate()
            .max_by_key(|(_, &n)| n)
            .expect("at least three sections");
        if max <= 1 {
            break;
        }
        alloc[i] -= 1;
    }
    for (s, n) in sections.iter().zip(alloc) {
        lines.push(Line::raw(""));
        lines.extend(s.lines(n, width));
    }

    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_keys(frame: &mut Frame, app: &App, area: Rect) {
    let line = match &app.filter_input {
        Some(input) => Line::from(vec![
            Span::raw(" "),
            Span::styled("/ ", Style::new().fg(theme::ACCENT).bold()),
            Span::styled(input.clone(), Style::new().fg(theme::TEXT)),
            Span::styled("▏", Style::new().fg(theme::ACCENT)),
            Span::styled("   ⏎ apply · esc cancel", Style::new().fg(theme::DIM)),
        ]),
        None => key_hints(&KEYS, area.width),
    };
    frame.render_widget(line, area);
}
