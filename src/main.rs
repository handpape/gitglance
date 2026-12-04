//! CLI 파싱, 터미널 초기화/복구, 이벤트 루프.

mod action;
mod app;
mod check;
mod config;
mod demo;
mod git_cli;
mod scan;
mod ui;
mod watch;
mod worker;

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

use anyhow::Result;
use clap::Parser;
use ratatui::{
    crossterm::{
        event::{self, Event},
        execute,
        terminal::{enable_raw_mode, EnterAlternateScreen},
    },
    DefaultTerminal,
};

use crate::{
    action::Action,
    app::{App, External, ExternalKind, Sort},
    config::{Config, SortKey},
    worker::{spawn_job, spawn_scan, Scanner},
};

/// `g` 를 한 번 누른 뒤 `g g` 를 기다리는 시간. 지나면 lazygit.
const G_WAIT: Duration = Duration::from_millis(600);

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
    #[arg(long, conflicts_with = "check")]
    json: bool,
    /// List repos that need attention (dirty, unpushed, conflict, error) and exit.
    /// Exit code 2 if there are any, 0 if all clean
    #[arg(long, conflicts_with = "demo")]
    check: bool,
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
    if cli.check {
        return run_check(&cli);
    }
    let (mut app, scanner, live, editor) = if cli.demo {
        (demo::app(), demo::scanner(), false, String::new())
    } else {
        // 설정·루트 오류는 TUI 를 띄우기 전에 종료 코드 1 로.
        let (app, scanner, editor) = live_setup(&cli)?;
        (app, scanner, true, editor)
    };
    // https://no-color.org — 값이 비어 있지 않으면 색을 끈다
    app.no_color = std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty());

    // ratatui::init 은 raw mode + alternate screen 을 켜고, 패닉 시 터미널을 복구하는 훅을 설치한다.
    let mut terminal = ratatui::init();
    let result = run(&mut terminal, app, scanner, live, &editor);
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

/// `--check`: 손봐야 할 저장소만 출력. 있으면 종료 코드 2 (치명적 오류 1 과 구분).
fn run_check(cli: &Cli) -> Result<()> {
    let (_, roots, opts) = load_scan_settings(cli)?;
    let paths = scan::discover(&roots, &opts)?;
    let repos = scan::scan_all(&paths);
    let (out, attention) = check::report(&repos);
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(out.as_bytes())?;
    stdout.flush()?;
    if attention {
        std::process::exit(2);
    }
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
fn live_setup(cli: &Cli) -> Result<(App, Scanner, String)> {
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
        commit: Arc::new(|repo: &Path, message: &str| {
            scan::detail::commit(repo, message).map_err(|e| e.to_string())
        }),
        history: Arc::new(|repo: &Path, limit: usize| {
            scan::detail::recent_commits(repo, limit).map_err(|e| e.to_string())
        }),
        stash_list: Arc::new(|repo: &Path| {
            scan::detail::stash_list(repo)
                .map(|v| {
                    v.into_iter()
                        .map(|e| app::StashItem {
                            index: e.index,
                            message: e.message,
                            time: e.time,
                        })
                        .collect()
                })
                .map_err(|e| e.to_string())
        }),
        stash_diff: Arc::new(|repo: &Path, index: usize| {
            scan::detail::stash_diff(repo, index).map_err(|e| e.to_string())
        }),
        discard: Arc::new(|repo: &Path, file: &str, untracked: bool| {
            scan::detail::discard(repo, file, untracked, &scan::detail::move_to_trash)
                .map_err(|e| format!("{e:#}"))
        }),
        pull: Arc::new(|repo: &Path| git_result(git_cli::pull(repo))),
    };
    Ok((app, scanner, config.editor.clone()))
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
fn run(
    terminal: &mut DefaultTerminal,
    mut app: App,
    scanner: Scanner,
    live: bool,
    editor: &str,
) -> Result<()> {
    // 디버그 빌드 전용: 패닉 시 터미널 복구 확인용.
    let debug_panic = cfg!(debug_assertions) && std::env::var_os("GITGLANCE_DEBUG_PANIC").is_some();
    let (tx, rx) = mpsc::channel();
    let mut last_tick: Option<Instant> = None;
    // 파일 감시: 실패하면 주기 재스캔으로 계속 간다
    let mut watcher = if live {
        let wtx = tx.clone();
        match watch::RepoWatcher::new(move |path| {
            let _ = wtx.send(Action::RepoChanged(path));
        }) {
            Ok(w) => Some(w),
            Err(e) => {
                app.update(Action::JobFailed {
                    repo: PathBuf::from("watch"),
                    message: format!("file watching unavailable: {e}"),
                });
                None
            }
        }
    } else {
        None
    };
    app.watching = watcher.is_some();
    // 감시 대상은 스캔이 끝날 때마다 맞춘다
    let mut watched_scan = None;
    let mut g_since: Option<Instant> = None;

    while !app.should_quit {
        // `g` 한 번 → 잠시 뒤 lazygit (`g g` 면 맨 위로)
        match (app.pending_g(), g_since) {
            (true, None) => g_since = Some(Instant::now()),
            (true, Some(t)) if t.elapsed() >= G_WAIT => {
                app.update(Action::GTimeout);
                g_since = None;
            }
            (false, _) => g_since = None,
            _ => {}
        }
        if let Some(ext) = app.external.clone() {
            app.update(Action::ExternalTaken);
            let result = if live {
                run_external(terminal, &ext, editor)
            } else {
                Err("demo mode: external tools are disabled".into())
            };
            app.update(Action::ExternalDone {
                repo: ext.name.clone(),
                result,
            });
            if live && ext.kind != ExternalKind::Copy && ext.kind != ExternalKind::Editor {
                // 셸·lazygit 에서 바꿨을 수 있다
                app.update(Action::Rescan);
            }
        }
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
        if let Some(w) = watcher.as_mut() {
            if app.scanning.is_none() && app.last_scan != watched_scan {
                watched_scan = app.last_scan;
                let paths: Vec<PathBuf> = app.repos.iter().map(|r| r.path.clone()).collect();
                if let Err(e) = w.set_repos(&paths) {
                    app.update(Action::JobFailed {
                        repo: PathBuf::from("watch"),
                        message: e.to_string(),
                    });
                }
            }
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

/// TUI 를 잠시 내리고 `f` 를 실행한 뒤 다시 올린다 (셸·lazygit 처럼 터미널을 쓰는 프로그램용).
fn suspended<T>(terminal: &mut DefaultTerminal, f: impl FnOnce() -> T) -> Result<T> {
    ratatui::restore();
    let out = f();
    enable_raw_mode()?;
    execute!(std::io::stdout(), EnterAlternateScreen)?;
    terminal.clear()?;
    Ok(out)
}

/// 에디터 명령 템플릿(`code {path}`)을 인자 목록으로. `{path}` 가 없으면 끝에 붙인다.
/// 템플릿을 먼저 나누고 바꿔 넣으므로 공백 있는 경로도 한 인자로 남는다.
fn editor_command(template: &str, path: &Path) -> Option<(String, Vec<String>)> {
    let path = path.display().to_string();
    let mut parts = template.split_whitespace().map(str::to_string);
    let prog = parts.next()?;
    let mut args: Vec<String> = parts.collect();
    if args.iter().any(|a| a.contains("{path}")) {
        for a in &mut args {
            *a = a.replace("{path}", &path);
        }
    } else {
        args.push(path);
    }
    Some((prog, args))
}

/// 외부 도구 실행. 성공 메시지 또는 에러 한 줄 (Log 용).
fn run_external(
    terminal: &mut DefaultTerminal,
    ext: &External,
    editor: &str,
) -> Result<String, String> {
    let path = &ext.path;
    match ext.kind {
        ExternalKind::Editor => {
            let (prog, args) =
                editor_command(editor, path).ok_or("editor command is empty in config")?;
            Command::new(&prog)
                .args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(|_| format!("opened in {prog}"))
                .map_err(|e| format!("could not run {prog}: {e}"))
        }
        ExternalKind::Copy => {
            let mut child = Command::new("pbcopy")
                .stdin(Stdio::piped())
                .spawn()
                .map_err(|e| format!("could not run pbcopy: {e}"))?;
            if let Some(stdin) = child.stdin.as_mut() {
                stdin
                    .write_all(path.display().to_string().as_bytes())
                    .map_err(|e| e.to_string())?;
            }
            child.wait().map_err(|e| e.to_string())?;
            Ok("copied path to clipboard".into())
        }
        ExternalKind::Shell => {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
            let status = suspended(terminal, || {
                println!("gitglance: {} — exit the shell to return", path.display());
                Command::new(&shell).current_dir(path).status()
            })
            .map_err(|e| e.to_string())?;
            status
                .map(|_| "shell closed".to_string())
                .map_err(|e| format!("could not run {shell}: {e}"))
        }
        ExternalKind::Lazygit => {
            let installed = Command::new("lazygit")
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok();
            if !installed {
                return Err("lazygit not found — install with: brew install lazygit".into());
            }
            let status = suspended(terminal, || {
                Command::new("lazygit").arg("-p").arg(path).status()
            })
            .map_err(|e| e.to_string())?;
            status
                .map(|_| "lazygit closed".to_string())
                .map_err(|e| format!("could not run lazygit: {e}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_template_keeps_path_with_spaces_as_one_arg() {
        let p = Path::new("/Users/me/my repo");
        assert_eq!(
            editor_command("code {path}", p),
            Some(("code".into(), vec!["/Users/me/my repo".into()]))
        );
        assert_eq!(
            editor_command("zed --new", p),
            Some((
                "zed".into(),
                vec!["--new".into(), "/Users/me/my repo".into()]
            ))
        );
        assert_eq!(editor_command("   ", p), None);
    }
}
