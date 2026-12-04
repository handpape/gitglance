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
    app::App,
    scan::repo::RepoInfo,
    worker::{spawn_scan, Scanner},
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
    let (app, scanner) = if cli.demo {
        (demo::app(), None)
    } else {
        let mut app = App::new();
        app.refresh_seconds = 10;
        app.update(Action::Rescan);
        (app, Some(placeholder_scanner()))
    };

    // ratatui::init 은 raw mode + alternate screen 을 켜고, 패닉 시 터미널을 복구하는 훅을 설치한다.
    let mut terminal = ratatui::init();
    let result = run(&mut terminal, app, scanner);
    // 에러로 빠져나와도 반드시 복구.
    ratatui::restore();
    result
}

/// 2단계 스캔 코어(별도 브랜치)를 합치기 전까지 쓰는 빈 스캐너.
fn placeholder_scanner() -> Scanner {
    Scanner {
        discover: Arc::new(Vec::new),
        collect: Arc::new(|p: &Path| RepoInfo {
            path: p.to_path_buf(),
            ..Default::default()
        }),
    }
}

fn tick() -> Action {
    let now = chrono::Local::now();
    Action::Tick {
        now: now.timestamp(),
        clock: now.format("%H:%M:%S").to_string(),
    }
}

/// 데모(scanner 없음)는 시각을 고정해서 시안과 같은 화면을 유지한다.
fn run(terminal: &mut DefaultTerminal, mut app: App, scanner: Option<Scanner>) -> Result<()> {
    // 디버그 빌드 전용: 패닉 시 터미널 복구 확인용.
    let debug_panic = cfg!(debug_assertions) && std::env::var_os("GITGLANCE_DEBUG_PANIC").is_some();
    let (tx, rx) = mpsc::channel();
    let mut last_tick: Option<Instant> = None;

    while !app.should_quit {
        if scanner.is_some() && last_tick.is_none_or(|t| t.elapsed() >= TICK) {
            app.update(tick());
            last_tick = Some(Instant::now());
        }
        if app.scan_requested {
            if let Some(s) = &scanner {
                spawn_scan(s.clone(), tx.clone());
            }
            app.update(Action::ScanLaunched);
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
                if let Some(action) = Action::from_key(key, app.filter_input.is_some()) {
                    app.update(action);
                }
            }
        }
    }
    Ok(())
}
