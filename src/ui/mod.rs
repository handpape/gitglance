//! draw(frame, &app) — UI 는 &App 만 읽는다.

pub mod dashboard;
pub mod detail;
pub mod push_modal;
pub mod theme;
pub mod widgets;

use ratatui::Frame;

use crate::app::{App, Screen};

pub fn draw(frame: &mut Frame, app: &App) {
    match app.screen {
        Screen::Dashboard => dashboard::draw(frame, app),
        Screen::Detail => detail::draw(frame, app),
    }
    if let Some(m) = &app.push_modal {
        push_modal::draw(frame, m, app.spinner);
    }
    if let Some(c) = &app.confirm {
        widgets::confirm_popup(frame, &c.title, &c.lines, &c.verb, c.danger);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        action::Action,
        app::{Job, Panel, Tab},
        demo,
    };
    use ratatui::{backend::TestBackend, style::Color, Terminal};

    fn render(app: &App) -> Terminal<TestBackend> {
        let mut terminal = Terminal::new(TestBackend::new(160, 40)).unwrap();
        terminal.draw(|f| draw(f, app)).unwrap();
        terminal
    }

    /// 경로는 홈 디렉터리 기준이라 머신마다 같다 (`~/dev/...`).
    #[test]
    fn snapshot_dashboard_default() {
        insta::assert_snapshot!(render(&demo::app()).backend());
    }

    #[test]
    fn snapshot_dashboard_dirty_tab() {
        let mut app = demo::app();
        app.update(Action::SetTab(Tab::Dirty));
        insta::assert_snapshot!(render(&app).backend());
    }

    #[test]
    fn snapshot_dashboard_filter_typing() {
        let mut app = demo::app();
        app.update(Action::StartFilter);
        for c in "chin".chars() {
            app.update(Action::FilterChar(c));
        }
        insta::assert_snapshot!(render(&app).backend());
    }

    #[test]
    fn empty_filter_shows_message() {
        let mut app = demo::app();
        app.update(Action::StartFilter);
        app.update(Action::FilterChar('z'));
        app.update(Action::FilterChar('z'));
        let t = render(&app);
        let text: String = t
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.contains("No repositories match this filter."));
    }

    /// 스냅샷은 글자만 비교하므로 핵심 색은 따로 확인한다.
    #[test]
    fn key_colors() {
        let t = render(&demo::app());
        let buf = t.backend().buffer();
        let find = |needle: &str| -> (u16, u16) {
            for y in 0..40u16 {
                let row: String = (0..160u16)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect();
                if let Some(byte) = row.find(needle) {
                    return (row[..byte].chars().count() as u16, y);
                }
            }
            panic!("{needle} not found");
        };
        // 배지
        let (x, y) = find("gitglance");
        assert_eq!(buf[(x, y)].bg, theme::ACCENT);
        assert_eq!(buf[(x, y)].fg, theme::BG);
        // 선택 행 배경 + 마커
        let (x, y) = find("▶");
        assert_eq!(buf[(x, y)].fg, theme::ACCENT);
        assert_eq!(buf[(x + 3, y)].bg, theme::SURFACE_SEL);
        // 상태 색
        let (x, y) = find("↓ behind");
        assert_eq!(buf[(x, y)].fg, theme::BEHIND);
        let (x, y) = find("◌ idle");
        assert_eq!(buf[(x, y)].fg, theme::DIM);
        // stale LAST 칸은 주황
        let (x, y) = find("58d");
        assert_eq!(buf[(x, y)].fg, theme::UNPUSHED);
        // 활성 탭
        let (x, y) = find("1 All 14");
        assert_eq!(buf[(x, y)].bg, theme::ACCENT);
        let (x, y) = find("2 Dirty 5");
        assert_eq!(buf[(x, y)].bg, Color::Reset);
    }

    /// 높이가 모자라면 Details 섹션이 `… N more` 로 줄고, 작은 크기에서도 패닉하지 않는다.
    #[test]
    fn details_shrink_and_small_sizes() {
        let mut app = demo::app();
        app.update(Action::MoveDown); // trikey: 파일 5개
        let mut terminal = Terminal::new(TestBackend::new(160, 22)).unwrap();
        terminal.draw(|f| draw(f, &app)).unwrap();
        let text: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(text.contains("more"), "expected '… N more'");
        for (w, h) in [(100, 28), (79, 20), (20, 5), (1, 1)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| draw(f, &app)).unwrap();
        }
    }

    /// 데모 백엔드로 쌓인 일을 바로 처리한다 (diff 불러오기 등).
    fn run_jobs(app: &mut App) {
        for _ in 0..5 {
            let jobs = std::mem::take(&mut app.jobs);
            if jobs.is_empty() {
                return;
            }
            for job in jobs {
                match job {
                    Job::LoadDiff { repo, file, staged } => app.update(Action::DiffLoaded {
                        result: Ok(demo::file_diff(&file)),
                        repo,
                        file,
                        staged,
                    }),
                    other => panic!("unexpected job in demo test: {other:?}"),
                }
            }
        }
    }

    fn detail_app() -> App {
        let mut app = demo::app();
        app.update(Action::OpenDetail);
        run_jobs(&mut app);
        app
    }

    fn text(t: &Terminal<TestBackend>) -> String {
        t.backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    #[test]
    fn snapshot_detail_keybar() {
        insta::assert_snapshot!(render(&detail_app()).backend());
    }

    #[test]
    fn snapshot_detail_staged_file_diff_focus() {
        let mut app = detail_app();
        app.update(Action::NextPanel); // Staged → Cargo.toml diff
        run_jobs(&mut app);
        app.update(Action::NextPanel); // Branches
        app.update(Action::NextPanel); // Diff
        assert_eq!(app.detail.as_ref().unwrap().focus, Panel::Diff);
        insta::assert_snapshot!(render(&app).backend());
    }

    #[test]
    fn snapshot_stage_confirm_popup() {
        let mut app = detail_app();
        app.update(Action::ToggleStage);
        insta::assert_snapshot!(render(&app).backend());
    }

    #[test]
    fn detail_other_tabs_render() {
        let mut app = detail_app();
        for (tab, needle) in [
            (crate::app::DetailTab::Branches, "fix/menu-flicker"),
            (crate::app::DetailTab::Commits, "Last commit"),
            (crate::app::DetailTab::Stash, "1 stash entry"),
        ] {
            app.update(Action::SetDetailTab(tab));
            assert!(text(&render(&app)).contains(needle), "{needle}");
        }
    }

    #[test]
    fn detail_diff_colors() {
        let t = render(&detail_app());
        let buf = t.backend().buffer();
        let find = |needle: &str| -> (u16, u16) {
            for y in 0..40u16 {
                let row: String = (0..160u16)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect();
                if let Some(byte) = row.find(needle) {
                    return (row[..byte].chars().count() as u16, y);
                }
            }
            panic!("{needle} not found");
        };
        let (x, y) = find("@@ -42,7");
        assert_eq!(buf[(x, y)].fg, theme::BEHIND);
        let (x, y) = find("Ok(k) => k");
        assert_eq!(buf[(x, y)].fg, theme::CLEAN);
        assert_eq!(buf[(x, y)].bg, theme::ADD_BG);
        let (x, y) = find("prompt_password()?;");
        assert_eq!(buf[(x, y)].fg, theme::DELETE);
        assert_eq!(buf[(x, y)].bg, theme::DEL_BG);
        let (x, y) = find("2 commits waiting 3h+");
        assert_eq!(buf[(x, y)].fg, theme::UNPUSHED);
    }

    #[test]
    fn detail_small_sizes_do_not_panic() {
        let app = detail_app();
        for (w, h) in [(100, 28), (79, 20), (20, 5), (1, 1)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| draw(f, &app)).unwrap();
        }
    }

    #[test]
    fn snapshot_push_modal() {
        let mut app = demo::app();
        app.update(Action::OpenPushModal);
        insta::assert_snapshot!(render(&app).backend());
    }

    #[test]
    fn push_modal_progress_and_close() {
        let mut app = demo::app();
        app.update(Action::OpenPushModal);
        app.update(Action::ModalSubmit);
        let t = text(&render(&app));
        assert!(t.contains("pushing…"), "spinner while pushing");
        let rows = app.push_modal.as_ref().unwrap().rows.clone();
        for (i, r) in rows.iter().filter(|r| r.checked).enumerate() {
            let result = if i == 0 {
                Ok(())
            } else {
                Err("rejected (non-fast-forward)".into())
            };
            app.update(Action::PushDone {
                repo: r.path.clone(),
                branch: r.branch.clone(),
                result,
                info: Box::new(
                    demo::repos()
                        .into_iter()
                        .find(|d| d.path == r.path)
                        .unwrap(),
                ),
            });
        }
        let t = text(&render(&app));
        assert!(t.contains("✓ pushed"));
        assert!(t.contains("✗ rejected"));
        assert!(t.contains("Close"));
    }
}
