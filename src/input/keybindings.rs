//! Default key map (tui-owned).

use crossterm::event::KeyEvent;

use super::Action;

pub fn map_key(key: &KeyEvent) -> Option<Action> {
    let _ = key;
    None
}
