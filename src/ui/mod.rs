//! Rendering (tui-owned). Entry point contract: `draw(frame, &App)`; must never panic on any size.

pub mod file_browser;
pub mod theme;

use ratatui::Frame;

use crate::app::App;

pub fn draw(frame: &mut Frame, app: &App) {
    let _ = (frame, app);
}
