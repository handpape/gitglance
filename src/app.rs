//! App 상태 + update(Action). 순수 로직, UI 없음.

use crate::action::Action;

#[derive(Debug, Default)]
pub struct App {
    pub should_quit: bool,
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    /// 상태 변경은 이 함수 하나로만 한다.
    pub fn update(&mut self, action: Action) {
        match action {
            Action::Quit => self.should_quit = true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quit_sets_flag() {
        let mut app = App::new();
        assert!(!app.should_quit);
        app.update(Action::Quit);
        assert!(app.should_quit);
    }
}
