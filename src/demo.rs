//! `--demo` 데이터 — DESIGN.md 8장 + 시안(Main.dc.html)과 같게 유지한다.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::{
    app::{App, LogEntry, LogKind, StashItem},
    scan::{
        detail::{DiffLine, DiffLineKind},
        repo::{BranchInfo, CommitInfo, FileChange, RepoInfo, UnixTime, WorktreeInfo},
    },
    worker::Scanner,
};

/// 데모의 "지금". 화면은 상대 시간만 보여서 값 자체는 중요하지 않다.
pub const NOW: UnixTime = 1_800_000_000;

const M: i64 = 60;
const H: i64 = 60 * M;
const D: i64 = 24 * H;

fn file(code: &str, path: &str, lines: Option<(usize, usize)>) -> FileChange {
    FileChange {
        path: path.into(),
        code: code.into(),
        additions: lines.map(|l| l.0),
        deletions: lines.map(|l| l.1),
    }
}

fn commit(id: &str, summary: &str, age: i64, files: usize) -> CommitInfo {
    CommitInfo {
        id: id.into(),
        summary: summary.into(),
        time: NOW - age,
        files_changed: files,
    }
}

fn branch(
    name: &str,
    upstream: Option<&str>,
    ahead: usize,
    merged: bool,
    head: bool,
) -> BranchInfo {
    BranchInfo {
        name: name.into(),
        upstream: upstream.map(Into::into),
        ahead,
        behind: 0,
        merged,
        is_head: head,
    }
}

/// 데모 저장소 경로: `~/dev/<rel>`
fn dev_path(rel: &str) -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("/"))
        .join("dev")
        .join(rel)
}

/// 저장소 하나의 공통 부분. 나머지 필드는 호출하는 쪽에서 채운다.
#[allow(clippy::too_many_arguments)]
fn repo(
    name: &str,
    branch_name: &str,
    has_upstream: bool,
    ahead: usize,
    behind: usize,
    stash: usize,
    age: i64,
    last_msg: &str,
    activity: [u32; 14],
) -> RepoInfo {
    let upstream = has_upstream.then(|| format!("origin/{branch_name}"));
    let path = dev_path(name);
    RepoInfo {
        name: name.into(),
        path,
        branch: branch_name.into(),
        detached: false,
        upstream: upstream.clone(),
        has_remote: true,
        ahead,
        behind,
        stash_count: stash,
        branches: vec![BranchInfo {
            behind,
            ..branch(branch_name, upstream.as_deref(), ahead, false, true)
        }],
        last_commit: Some(commit("0000000", last_msg, age, 1)),
        last_activity: Some(NOW - age),
        activity_14d: Some(activity.to_vec()),
        ..Default::default()
    }
}

/// 변경 파일 수를 staged/unstaged 목록에서 다시 센다.
fn with_files(mut r: RepoInfo, unstaged: Vec<FileChange>, staged: Vec<FileChange>) -> RepoInfo {
    r.untracked = unstaged.iter().filter(|f| f.code == "??").count();
    r.modified = unstaged.iter().filter(|f| f.code != "??").count() + staged.len();
    r.unstaged = unstaged;
    r.staged = staged;
    r
}

pub fn repos() -> Vec<RepoInfo> {
    let mut keybar = with_files(
        repo(
            "keybar",
            "main",
            true,
            2,
            0,
            1,
            12 * M,
            "feat: touch id unlock",
            [0, 1, 0, 2, 3, 0, 0, 1, 4, 2, 0, 3, 5, 4],
        ),
        vec![
            file("M", "src/vault.rs", Some((4, 1))),
            file("M", "src/ui/menu.rs", Some((12, 7))),
            file("??", "notes.md", None),
        ],
        vec![file("M", "Cargo.toml", Some((1, 0)))],
    );
    keybar.unpushed_commits = vec![
        commit("a3f9c21", "feat: touch id unlock", 3 * H, 3),
        commit("91be0d4", "refactor: split vault module", 5 * H, 5),
    ];
    keybar
        .branches
        .push(branch("feat/touch-id", None, 0, false, false));
    keybar.worktrees = vec![
        WorktreeInfo {
            name: "keybar-touchid".into(),
            path: dev_path("keybar-touchid"),
            branch: "feat/touch-id".into(),
            modified: 2,
            ahead: 1,
            ..Default::default()
        },
        WorktreeInfo {
            name: "menu-fix".into(),
            path: dev_path("keybar/.claude/worktrees/menu-fix"),
            branch: "fix/menu-flicker".into(),
            missing: true,
            ..Default::default()
        },
    ];
    keybar.branches.push(branch(
        "fix/menu-flicker",
        Some("origin/fix/menu-flicker"),
        0,
        true,
        false,
    ));

    let mut trikey = with_files(
        repo(
            "trikey",
            "feat/triple-tap",
            false,
            0,
            0,
            0,
            H,
            "wip: detect 3x keydown window",
            [0, 0, 0, 0, 0, 0, 1, 2, 3, 0, 1, 2, 4, 2],
        ),
        vec![
            file("M", "Sources/KeyMonitor.swift", None),
            file("M", "Sources/InputSource.swift", None),
            file("M", "Sources/App.swift", None),
            file("M", "README.md", None),
            file("M", "Package.swift", None),
        ],
        vec![],
    );
    trikey.unpushed_commits = vec![commit("e1c0a77", "wip: detect 3x keydown window", H, 3)];

    let daily = with_files(
        repo(
            "daily-chinese",
            "main",
            true,
            0,
            0,
            0,
            5 * H,
            "fix: pinyin tone marks",
            [1, 1, 2, 0, 1, 1, 2, 0, 1, 2, 1, 0, 1, 1],
        ),
        vec![
            file("M", "App/LessonView.swift", None),
            file("M", "App/Store.swift", None),
        ],
        vec![],
    );

    let mut hanzi = with_files(
        repo(
            "hanzi-deckbuilder",
            "dev",
            true,
            4,
            0,
            0,
            26 * H,
            "feat: radical combo cards",
            [0, 0, 0, 0, 2, 3, 1, 0, 4, 5, 3, 2, 1, 0],
        ),
        vec![file("M", "src/cards.rs", None)],
        vec![],
    );
    hanzi.unpushed_commits = vec![
        commit("4c2e9a0", "feat: radical combo cards", 26 * H, 2),
        commit("77ad102", "feat: deck shuffle", 28 * H, 1),
        commit("0b9e3f1", "chore: assets", 2 * D, 6),
        commit("d12f8c3", "test: combo rules", 2 * D + 3 * H, 1),
    ];

    let economy = repo(
        "economy-web-game",
        "main",
        true,
        0,
        0,
        0,
        30 * H,
        "feat: market price ticks",
        [0, 0, 0, 0, 0, 1, 2, 3, 2, 4, 1, 2, 1, 0],
    );
    let vocab = repo(
        "vocab-answer-extractor",
        "main",
        true,
        0,
        3,
        0,
        2 * D,
        "feat: batch OCR",
        [0, 1, 3, 2, 0, 0, 1, 2, 1, 0, 0, 1, 0, 0],
    );
    let mut team = repo(
        "team-tasks",
        "main",
        true,
        0,
        0,
        2,
        3 * D,
        "fix: due date sort",
        [2, 1, 3, 2, 1, 0, 0, 1, 1, 0, 1, 0, 0, 0],
    );
    team.worktrees = vec![WorktreeInfo {
        name: "team-tasks-release".into(),
        path: dev_path("team-tasks-release"),
        branch: "release".into(),
        upstream: Some("origin/release".into()),
        ..Default::default()
    }];
    let idea = repo(
        "idea-inbox",
        "main",
        true,
        0,
        0,
        0,
        6 * D,
        "feat: quick capture hotkey",
        [1, 2, 0, 3, 2, 1, 1, 0, 0, 0, 0, 0, 0, 0],
    );

    let mut korean = repo(
        "korean-pronunciation",
        "ui-rework",
        false,
        0,
        0,
        0,
        9 * D,
        "ui: waveform view",
        [3, 2, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    );
    korean.unpushed_commits = vec![
        commit("5a0c7e2", "ui: waveform view", 9 * D, 2),
        commit("c33b190", "ui: new palette", 10 * D, 3),
    ];

    let launcher = repo(
        "project-launcher",
        "main",
        true,
        0,
        0,
        0,
        12 * D,
        "feat: resume card",
        [1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    );
    let spider = repo(
        "spider-notify",
        "main",
        true,
        0,
        0,
        0,
        24 * D,
        "anim: web drop",
        [0; 14],
    );
    let cat = with_files(
        repo(
            "desktop-cat",
            "main",
            true,
            0,
            0,
            0,
            31 * D,
            "sprite: walk cycle",
            [0; 14],
        ),
        vec![
            file("M", "Sources/CatSprite.swift", None),
            file("??", "assets/cat_sleep.png", None),
            file("??", "assets/cat_yawn.png", None),
        ],
        vec![],
    );
    let juju = repo(
        "juju_store",
        "main",
        true,
        0,
        1,
        0,
        40 * D,
        "db: seed products",
        [0; 14],
    );
    let dotfiles = repo(
        "dotfiles",
        "main",
        true,
        0,
        0,
        0,
        58 * D,
        "zsh: aliases",
        [0; 14],
    );

    vec![
        keybar, trikey, daily, hanzi, economy, vocab, team, idea, korean, launcher, spider, cat,
        juju, dotfiles,
    ]
}

fn log(time: &str, repo: &str, message: &str, kind: LogKind) -> LogEntry {
    LogEntry {
        time: time.into(),
        repo: repo.into(),
        message: message.into(),
        kind,
    }
}

/// 데모 App: 시안 1번 화면 상태.
pub fn app() -> App {
    let mut app = App::new();
    app.repos = repos();
    app.now = NOW;
    app.root_label = "~/dev".into();
    app.last_scan = Some(NOW - 2);
    app.auto_fetch_minutes = 5;
    // 오래된 것부터 넣으면 최신이 위로 온다.
    app.push_log(log(
        "16:16:30",
        "keybar",
        "2 commits not pushed for 3h",
        LogKind::Warning,
    ));
    app.push_log(log(
        "16:20:51",
        "trikey",
        "branch feat/triple-tap has no upstream",
        LogKind::Warning,
    ));
    app.push_log(log(
        "16:21:04",
        "vocab-answer-extractor",
        "3 new commits on origin/main",
        LogKind::Remote,
    ));
    app.push_log(log(
        "16:21:04",
        "fetch",
        "14 repos ok (1.8s)",
        LogKind::Success,
    ));
    app
}

fn line(kind: DiffLineKind, old_no: Option<u32>, new_no: Option<u32>, text: &str) -> DiffLine {
    DiffLine {
        kind,
        old_no,
        new_no,
        text: text.into(),
    }
}

/// 데모 diff — keybar `src/vault.rs` 는 시안(Detail.dc.html)과 같게.
pub fn file_diff(file: &str) -> Vec<DiffLine> {
    use DiffLineKind::*;
    let ctx = |o, n, t| line(Context, Some(o), Some(n), t);
    match file {
        "src/vault.rs" => vec![
            line(Hunk, None, None, "@@ -42,7 +42,11 @@ impl Vault {"),
            ctx(42, 42, "    pub fn unlock(&mut self) -> Result<()> {"),
            line(Del, Some(43), None, "        let key = prompt_password()?;"),
            line(
                Add,
                None,
                Some(43),
                r#"        let key = match touch_id::authenticate("Unlock Keybar") {"#,
            ),
            line(Add, None, Some(44), "            Ok(k) => k,"),
            line(
                Add,
                None,
                Some(45),
                "            Err(_) => prompt_password()?,",
            ),
            line(Add, None, Some(46), "        };"),
            ctx(44, 47, "        self.open(&key)"),
            ctx(45, 48, "    }"),
            ctx(46, 49, ""),
            ctx(47, 50, "    pub fn lock(&mut self) {"),
            ctx(48, 51, "        self.key.zeroize();"),
            ctx(49, 52, "    }"),
        ],
        "Cargo.toml" => vec![
            line(Hunk, None, None, "@@ -9,6 +9,7 @@ [dependencies]"),
            ctx(9, 9, r#"anyhow = "1""#),
            ctx(10, 10, r#"keyring = "3""#),
            line(Add, None, Some(11), r#"touch-id = "0.3""#),
            ctx(11, 12, r#"zeroize = "1""#),
        ],
        "notes.md" => vec![
            line(Meta, None, None, "new file"),
            line(Add, None, Some(1), "# notes"),
            line(
                Add,
                None,
                Some(2),
                "- touch id fallback when the sensor is busy",
            ),
        ],
        _ => vec![line(
            Meta,
            None,
            None,
            "demo data has no diff for this file",
        )],
    }
}

/// 데모용 백엔드: git 을 읽지 않고, 쓰기는 거부한다.
pub fn scanner() -> Scanner {
    Scanner {
        discover: Arc::new(Vec::new),
        collect: Arc::new(|p: &Path| {
            repos()
                .into_iter()
                .find(|r| r.path == p)
                .unwrap_or_default()
        }),
        load_detail: Arc::new(|p: &Path| {
            repos()
                .into_iter()
                .find(|r| r.path == p)
                .ok_or_else(|| "not a demo repository".to_string())
        }),
        diff: Arc::new(|_: &Path, file: &str, _: bool| Ok(file_diff(file))),
        toggle: Arc::new(|_: &Path, _: &str, _: bool| Err("demo mode is read-only".to_string())),
        fetch: Arc::new(|_: &Path| Err("demo mode has no network".to_string())),
        push: Arc::new(|_: &Path, _: &str, _: bool| Err("demo mode is read-only".to_string())),
        delete_branch: Arc::new(|_: &Path, _: &str| Err("demo mode is read-only".to_string())),
        fetch_concurrency: 4,
        commit: Arc::new(|_: &Path, _: &str| Err("demo mode is read-only".to_string())),
        history: Arc::new(|p: &Path, limit: usize| Ok(history(p, limit))),
        stash_list: Arc::new(|p: &Path| Ok(stashes(p))),
        stash_diff: Arc::new(|_: &Path, _: usize| Ok(stash_diff())),
        discard: Arc::new(|_: &Path, _: &str, _: bool| Err("demo mode is read-only".to_string())),
        pull: Arc::new(|_: &Path| Err("demo mode has no network".to_string())),
    }
}

/// 데모 최근 커밋: 안 올린 커밋 + 마지막 커밋 + 지어낸 예전 커밋 몇 개
pub fn history(path: &Path, limit: usize) -> Vec<CommitInfo> {
    let Some(r) = repos().into_iter().find(|r| r.path == path) else {
        return Vec::new();
    };
    let mut out = r.unpushed_commits.clone();
    if let Some(last) = &r.last_commit {
        if !out.iter().any(|c| c.summary == last.summary) {
            out.push(CommitInfo {
                id: "7e21b04".into(),
                ..last.clone()
            });
        }
    }
    let base = out.last().map_or(NOW, |c| c.time);
    for (i, (id, msg)) in [
        ("5d9a2f1", "chore: bump deps"),
        ("c08e7b3", "fix: menu bar icon size"),
        ("19af640", "feat: settings window"),
    ]
    .into_iter()
    .enumerate()
    {
        out.push(commit(id, msg, NOW - base + (i as i64 + 1) * D, 2));
    }
    out.truncate(limit);
    out
}

/// 데모 stash: keybar 1개, team-tasks 2개 (DESIGN 8장 개수)
pub fn stashes(path: &Path) -> Vec<StashItem> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let item = |index, message: &str, age| StashItem {
        index,
        message: message.into(),
        time: NOW - age,
    };
    match name {
        "keybar" => vec![item(
            0,
            "WIP on main: 91be0d4 refactor: split vault module",
            6 * H,
        )],
        "team-tasks" => vec![
            item(0, "WIP on main: try kanban drag", 3 * D),
            item(1, "On main: due date experiments", 5 * D),
        ],
        _ => Vec::new(),
    }
}

pub fn stash_diff() -> Vec<DiffLine> {
    use DiffLineKind::*;
    vec![
        line(Meta, None, None, "src/ui/menu.rs"),
        line(Hunk, None, None, "@@ -12,4 +12,5 @@ fn build_menu() {"),
        line(Context, Some(12), Some(12), "    let menu = Menu::new();"),
        line(Add, None, Some(13), "    menu.add(Item::separator());"),
        line(Context, Some(13), Some(14), "    menu.add(lock_item());"),
    ]
}
