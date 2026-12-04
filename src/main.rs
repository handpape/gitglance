//! CLI 파싱, 터미널 초기화/복구, 이벤트 루프.

mod action;
mod app;
mod config;
mod demo;
mod git_cli;
mod scan;
mod ui;
mod worker;

use std::{
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

use anyhow::Result;
use clap::Parser;
use ratatui::{
    crossterm::event::{self, Event},
    DefaultTerminal,
};

use crate::{
    action::Action,
    app::{App, Sort},
    config::{Config, SortKey},
    worker::{spawn_job, spawn_scan, Scanner},
};

/// Tick 간격 (현재 시각·주기 재스캔 판정)
const TICK: Duration = Duration::from_millis(500);

/// 여러 폴더의 git 저장소 상태를 한 화면에.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli {
    /// Root folders to scan (default: config `roots`, or the current folder)
    roots: Vec<PathBuf>,
    /// Max folder depth to search for repositories
    #[arg(long)]
    depth: Option<usize>,
    /// Show fake data without reading git
    #[arg(long)]
    demo: bool,
    /// Print scan results as JSON and exit
    #[arg(long)]
    json: bool,
    /// Config file path
    #[arg(long)]
    config: Option<PathBuf>,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    if cli.json {
        // 에러면 anyhow 가 메시지를 찍고 종료 코드 1.
        return run_json(&cli);
    }
    let (app, scanner, live) = if cli.demo {
        (demo::app(), demo::scanner(), false)
    } else {
        // 설정·루트 오류는 TUI 를 띄우기 전에 종료 코드 1 로.
        let (app, scanner) = live_setup(&cli)?;
        (app, scanner, true)
    };

    // ratatui::init 은 raw mode + alternate screen 을 켜고, 패닉 시 터미널을 복구하는 훅을 설치한다.
    let mut terminal = ratatui::init();
    let result = run(&mut terminal, app, scanner, live);
    // 에러로 빠져나와도 반드시 복구.
    ratatui::restore();
    result
}

/// `--json`: TUI 없이 스캔 결과를 출력하고 끝낸다.
fn run_json(cli: &Cli) -> Result<()> {
    let (_, roots, opts) = load_scan_settings(cli)?;
    let paths = scan::discover(&roots, &opts)?;
    let repos = scan::scan_all(&paths);
    println!("{}", serde_json::to_string_pretty(&repos)?);
    Ok(())
}

/// 설정 + 루트 + 탐색 옵션. 루트가 없으면 에러.
fn load_scan_settings(cli: &Cli) -> Result<(Config, Vec<PathBuf>, scan::DiscoverOptions)> {
    let config = Config::load(cli.config.as_deref())?;
    let roots = config.resolve_roots(&cli.roots);
    for root in &roots {
        if !root.is_dir() {
            anyhow::bail!("root folder not found: {}", root.display());
        }
    }
    let opts = scan::DiscoverOptions {
        max_depth: cli.depth.unwrap_or(config.max_depth),
        ignore: config.ignore.clone(),
    };
    Ok((config, roots, opts))
}

/// 실제 저장소용 App 과 스캐너. 첫 스캔은 요청만 해 두고 루프에서 띄운다 (화면이 먼저 뜨게).
fn live_setup(cli: &Cli) -> Result<(App, Scanner)> {
    let (config, roots, opts) = load_scan_settings(cli)?;
    let mut app = App::new();
    app.stale_days = config.stale_days;
    app.refresh_seconds = config.refresh_seconds;
    app.auto_fetch_minutes = u32::try_from(config.fetch_interval_minutes).unwrap_or(u32::MAX);
    app.sort = match config.default_sort {
        SortKey::Activity => Sort::Activity,
        SortKey::Status => Sort::Status,
        SortKey::Name => Sort::Name,
    };
    app.root_label = roots
        .iter()
        .map(|r| scan::display_path(r))
        .collect::<Vec<_>>()
        .join(", ");
    app.update(Action::Rescan);

    let scanner = Scanner {
        // 루트가 스캔 사이에 사라지면 빈 목록 (행이 모두 빠진다)
        discover: Arc::new(move || scan::discover(&roots, &opts).unwrap_or_default()),
        collect: Arc::new(collect_safe),
        load_detail: Arc::new(|p: &Path| {
            let mut info = collect_safe(p);
            if let Some(e) = &info.error {
                return Err(e.clone());
            }
            scan::detail::fill_detail(&mut info, chrono::Local::now().timestamp())
                .map_err(|e| e.to_string())?;
            Ok(info)
        }),
        diff: Arc::new(|repo: &Path, file: &str, staged: bool| {
            scan::detail::file_diff(repo, file, staged).map_err(|e| e.to_string())
        }),
        toggle: Arc::new(|repo: &Path, file: &str, staged: bool| {
            scan::detail::toggle_stage(repo, file, staged).map_err(|e| e.to_string())
        }),
        fetch: Arc::new(|repo: &Path| git_result(git_cli::fetch(repo))),
        push: Arc::new(|repo: &Path, branch: &str, has_upstream: bool| {
            git_result(git_cli::push(repo, branch, has_upstream))
        }),
        delete_branch: Arc::new(|repo: &Path, name: &str| {
            git_result(git_cli::delete_branch(repo, name))
        }),
        fetch_concurrency: config.fetch_concurrency.max(1),
    };
    Ok((app, scanner))
}

/// git 명령 결과 → 성공이면 Ok, 아니면 stderr 첫 줄
fn git_result(r: anyhow::Result<git_cli::GitOutput>) -> Result<(), String> {
    match r {
        Ok(out) if out.success => Ok(()),
        Ok(out) => Err(out.error_line()),
        Err(e) => Err(e.to_string()),
    }
}

/// 한 저장소에서 패닉이 나도 그 행만 error
fn collect_safe(p: &Path) -> scan::repo::RepoInfo {
    std::panic::catch_unwind(|| scan::repo::collect(p))
        .unwrap_or_else(|_| scan::repo::error_info(p, "panic while reading repository"))
}

fn tick() -> Action {
    let now = chrono::Local::now();
    Action::Tick {
        now: now.timestamp(),
        clock: now.format("%H:%M:%S").to_string(),
    }
}

/// 데모(`live` 아님)는 시각을 고정해서 시안과 같은 화면을 유지한다.
fn run(terminal: &mut DefaultTerminal, mut app: App, scanner: Scanner, live: bool) -> Result<()> {
    // 디버그 빌드 전용: 패닉 시 터미널 복구 확인용.
    let debug_panic = cfg!(debug_assertions) && std::env::var_os("GITGLANCE_DEBUG_PANIC").is_some();
    let (tx, rx) = mpsc::channel();
    let mut last_tick: Option<Instant> = None;

    while !app.should_quit {
        if live && last_tick.is_none_or(|t| t.elapsed() >= TICK) {
            app.update(tick());
            last_tick = Some(Instant::now());
        }
        if app.scan_requested {
            spawn_scan(scanner.clone(), tx.clone());
            app.update(Action::ScanLaunched);
        }
        if !app.jobs.is_empty() {
            for job in app.jobs.clone() {
                spawn_job(job, scanner.clone(), tx.clone());
            }
            app.update(Action::JobsTaken);
        }
        while let Ok(action) = rx.try_recv() {
            app.update(action);
        }

        terminal.draw(|frame| ui::draw(frame, &app))?;
        if debug_panic {
            panic!("GITGLANCE_DEBUG_PANIC: intentional panic");
        }
        if event::poll(Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                if let Some(action) = Action::from_key(key, app.key_context()) {
                    app.update(action);
                }
            }
        }
    }
    Ok(())
}
