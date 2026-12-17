//! Default key map for the main view (tui-owned).
//!
//! Queue reordering: Ctrl+↑/Ctrl+↓ or Shift+K/Shift+J (`K`/`J`); plain `k`/`j` move the cursor.
//! Seeking: ←/h →/l ±5 s, Shift+←/H Shift+→/L ±30 s.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::Action;

pub fn map_key(key: &KeyEvent) -> Option<Action> {
    use Action::*;
    if key.kind == KeyEventKind::Release {
        return None;
    }
    let m = key.modifiers;
    if m.contains(KeyModifiers::CONTROL) {
        return match key.code {
            KeyCode::Char('c' | 'C') => Some(Quit),
            KeyCode::Up | KeyCode::Char('k' | 'K') => Some(MoveUp),
            KeyCode::Down | KeyCode::Char('j' | 'J') => Some(MoveDown),
            _ => None,
        };
    }
    if m.contains(KeyModifiers::ALT) {
        return None;
    }
    let shift = m.contains(KeyModifiers::SHIFT);
    Some(match key.code {
        KeyCode::Char(' ') => TogglePlay,
        KeyCode::Char('o' | 'O') => OpenBrowser,
        KeyCode::Enter => Confirm,
        KeyCode::Esc => Back,
        KeyCode::Up | KeyCode::Char('k') => Up,
        KeyCode::Down | KeyCode::Char('j') => Down,
        KeyCode::Char('K') => MoveUp,
        KeyCode::Char('J') => MoveDown,
        KeyCode::Left if shift => SeekBy(-30),
        KeyCode::Right if shift => SeekBy(30),
        KeyCode::Char('H') => SeekBy(-30),
        KeyCode::Char('L') => SeekBy(30),
        KeyCode::Left | KeyCode::Char('h') => SeekBy(-5),
        KeyCode::Right | KeyCode::Char('l') => SeekBy(5),
        KeyCode::Char('n' | 'N') => Next,
        KeyCode::Char('p' | 'P') => Prev,
        KeyCode::Char('+' | '=') => VolumeBy(5),
        KeyCode::Char('-' | '_') => VolumeBy(-5),
        KeyCode::Char('m' | 'M') => ToggleMute,
        KeyCode::Char('v' | 'V') => CycleVisualizer,
        KeyCode::Char('f' | 'F') => ToggleFullscreen,
        KeyCode::Char('t' | 'T') => CycleTheme,
        KeyCode::Char('c' | 'C') => CycleArtwork,
        KeyCode::Char('s' | 'S') => ToggleShuffle,
        KeyCode::Char('r' | 'R') => CycleRepeat,
        KeyCode::Char('d' | 'D') | KeyCode::Delete => RemoveFromQueue,
        KeyCode::Char('b' | 'B') => ToggleFavorite,
        KeyCode::Char('/') => Search,
        KeyCode::Tab => FocusNext,
        KeyCode::BackTab => FocusPrev,
        KeyCode::Char('?') => ToggleHelp,
        KeyCode::Char('q' | 'Q') => Quit,
        KeyCode::Char('x' | 'X') => Stop,
        KeyCode::PageUp => PageUp,
        KeyCode::PageDown => PageDown,
        KeyCode::Home | KeyCode::Char('g') => Top,
        KeyCode::End | KeyCode::Char('G') => Bottom,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventState;

    fn k(code: KeyCode, m: KeyModifiers) -> Option<Action> {
        map_key(&KeyEvent::new(code, m))
    }

    #[test]
    fn mapping() {
        use Action::*;
        let n = KeyModifiers::NONE;
        let s = KeyModifiers::SHIFT;
        let c = KeyModifiers::CONTROL;
        assert_eq!(k(KeyCode::Char(' '), n), Some(TogglePlay));
        assert_eq!(k(KeyCode::Char('c'), c), Some(Quit));
        assert_eq!(k(KeyCode::Char('q'), n), Some(Quit));
        assert_eq!(k(KeyCode::Char('Q'), s), Some(Quit));
        assert_eq!(k(KeyCode::Char('N'), s), Some(Next));
        assert_eq!(k(KeyCode::Char('k'), n), Some(Up));
        assert_eq!(k(KeyCode::Char('K'), s), Some(MoveUp));
        assert_eq!(k(KeyCode::Up, c), Some(MoveUp));
        assert_eq!(k(KeyCode::Down, c), Some(MoveDown));
        assert_eq!(k(KeyCode::Left, n), Some(SeekBy(-5)));
        assert_eq!(k(KeyCode::Left, s), Some(SeekBy(-30)));
        assert_eq!(k(KeyCode::Char('L'), s), Some(SeekBy(30)));
        assert_eq!(k(KeyCode::Char('+'), s), Some(VolumeBy(5)));
        assert_eq!(k(KeyCode::Char('='), n), Some(VolumeBy(5)));
        assert_eq!(k(KeyCode::Char('-'), n), Some(VolumeBy(-5)));
        assert_eq!(k(KeyCode::Char('?'), s), Some(ToggleHelp));
        assert_eq!(k(KeyCode::BackTab, s), Some(FocusPrev));
        assert_eq!(k(KeyCode::Delete, n), Some(RemoveFromQueue));
        assert_eq!(k(KeyCode::Char('a'), n), None);
        assert_eq!(k(KeyCode::Char('x'), c), None);
        let mut rel = KeyEvent::new(KeyCode::Char('q'), n);
        rel.kind = KeyEventKind::Release;
        rel.state = KeyEventState::NONE;
        assert_eq!(map_key(&rel), None);
    }
}
