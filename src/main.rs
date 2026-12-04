//! CLI 파싱, 터미널 초기화/복구, 이벤트 루프.

mod action;
mod app;
mod config;
mod git_cli;
mod scan;
mod ui;
mod worker;

use std::{path::PathBuf, time::Duration};

use anyhow::Result;
use clap::Parser;
use ratatui::{
    crossterm::event::{self, Event},
    DefaultTerminal,
};

use crate::{action::Action, app::App};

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

    // ratatui::init 은 raw mode + alternate screen 을 켜고, 패닉 시 터미널을 복구하는 훅을 설치한다.
    let mut terminal = ratatui::init();
    let result = run(&mut terminal);
    // 에러로 빠져나와도 반드시 복구.
    ratatui::restore();
    result
}

/// `--json`: TUI 없이 스캔 결과를 출력하고 끝낸다.
fn run_json(cli: &Cli) -> Result<()> {
    let config = config::Config::load(cli.config.as_deref())?;
    let roots = config.resolve_roots(&cli.roots);
    let opts = scan::DiscoverOptions {
        max_depth: cli.depth.unwrap_or(config.max_depth),
        ignore: config.ignore.clone(),
    };
    let paths = scan::discover(&roots, &opts)?;
    let repos = scan::scan_all(&paths);
    println!("{}", serde_json::to_string_pretty(&repos)?);
    Ok(())
}

fn run(terminal: &mut DefaultTerminal) -> Result<()> {
    let mut app = App::new();
    // 디버그 빌드 전용: 패닉 시 터미널 복구 확인용.
    let debug_panic = cfg!(debug_assertions) && std::env::var_os("GITGLANCE_DEBUG_PANIC").is_some();

    while !app.should_quit {
        terminal.draw(|frame| ui::draw(frame, &app))?;
        if debug_panic {
            panic!("GITGLANCE_DEBUG_PANIC: intentional panic");
        }
        if event::poll(Duration::from_millis(250))? {
            if let Event::Key(key) = event::read()? {
                if let Some(action) = Action::from_key(key) {
                    app.update(action);
                }
            }
        }
    }
    Ok(())
}
