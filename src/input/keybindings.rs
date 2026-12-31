//! Default key map for the main view.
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
        KeyCode::Char('s' | 'S') => ToggleShuffle,
        KeyCode::Char('r' | 'R') => CycleRepeat,
        KeyCode::Char('d' | 'D') | KeyCode::Delete => RemoveFromQueue,
        KeyCode::Char('c') | KeyCode::Insert => ToggleMark,
        KeyCode::Char('u') => UndoRemove,
        KeyCode::Char('C') => ClearQueue,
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

/// Action names accepted in the `[keys]` config table.
pub const ACTION_NAMES: &[(&str, Action)] = &[
    ("quit", Action::Quit),
    ("play_pause", Action::TogglePlay),
    ("stop", Action::Stop),
    ("next", Action::Next),
    ("previous", Action::Prev),
    ("seek_back", Action::SeekBy(-5)),
    ("seek_forward", Action::SeekBy(5)),
    ("seek_back_long", Action::SeekBy(-30)),
    ("seek_forward_long", Action::SeekBy(30)),
    ("volume_up", Action::VolumeBy(5)),
    ("volume_down", Action::VolumeBy(-5)),
    ("mute", Action::ToggleMute),
    ("visualizer", Action::CycleVisualizer),
    ("fullscreen", Action::ToggleFullscreen),
    ("theme", Action::CycleTheme),
    ("shuffle", Action::ToggleShuffle),
    ("repeat", Action::CycleRepeat),
    ("open", Action::OpenBrowser),
    ("remove", Action::RemoveFromQueue),
    ("mark", Action::ToggleMark),
    ("undo_remove", Action::UndoRemove),
    ("clear_queue", Action::ClearQueue),
    ("move_up", Action::MoveUp),
    ("move_down", Action::MoveDown),
    ("favorite", Action::ToggleFavorite),
    ("search", Action::Search),
    ("help", Action::ToggleHelp),
];

/// Parse `"n"`, `"ctrl+right"`, `"space"`, `"f5"`, `"shift+tab"`… into a key + modifiers.
/// Shift is folded into the character for letters (`"N"` = Shift+n).
pub fn parse_key(spec: &str) -> Option<(KeyCode, KeyModifiers)> {
    let mut mods = KeyModifiers::NONE;
    let mut parts: Vec<&str> = spec.split('+').collect();
    // A bare "+" key splits into ["", ""].
    let last = if spec.ends_with("++") || spec == "+" {
        parts.truncate(parts.len().saturating_sub(2));
        "+"
    } else {
        parts.pop()?
    };
    for m in parts {
        match m.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= KeyModifiers::CONTROL,
            "alt" | "option" => mods |= KeyModifiers::ALT,
            "shift" => mods |= KeyModifiers::SHIFT,
            _ => return None,
        }
    }
    let lower = last.to_ascii_lowercase();
    let code = match lower.as_str() {
        "space" => KeyCode::Char(' '),
        "enter" | "return" => KeyCode::Enter,
        "esc" | "escape" => KeyCode::Esc,
        "tab" if mods.contains(KeyModifiers::SHIFT) => KeyCode::BackTab,
        "tab" => KeyCode::Tab,
        "backtab" => KeyCode::BackTab,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "pageup" => KeyCode::PageUp,
        "pagedown" => KeyCode::PageDown,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "delete" | "del" => KeyCode::Delete,
        "insert" | "ins" => KeyCode::Insert,
        "backspace" => KeyCode::Backspace,
        f if f.len() > 1 && f.starts_with('f') => KeyCode::F(f[1..].parse().ok()?),
        _ => {
            let mut chars = last.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            if mods.contains(KeyModifiers::SHIFT) && c.is_alphabetic() {
                mods.remove(KeyModifiers::SHIFT);
                KeyCode::Char(c.to_uppercase().next().unwrap_or(c))
            } else {
                KeyCode::Char(c)
            }
        }
    };
    if matches!(code, KeyCode::Char(_) | KeyCode::BackTab) {
        mods.remove(KeyModifiers::SHIFT);
    }
    Some((code, mods))
}

/// Default map plus user bindings from the `[keys]` config table (user bindings win).
/// ponytail: bindings are additive; unbinding a default needs an explicit "none" action later.
#[derive(Clone, Debug, Default)]
pub struct Keymap {
    custom: Vec<(KeyCode, KeyModifiers, Action)>,
}

impl Keymap {
    /// Build from `action name -> [key specs]`; unknown names/keys become warnings.
    pub fn from_config(
        keys: &std::collections::BTreeMap<String, Vec<String>>,
    ) -> (Self, Vec<String>) {
        let mut map = Keymap::default();
        let mut warnings = Vec::new();
        for (name, specs) in keys {
            if name == "artwork" {
                continue;
            } // Retired binding in legacy configs.
            let Some(&(_, action)) = ACTION_NAMES.iter().find(|(n, _)| n == name) else {
                warnings.push(format!("keys.{name}: unknown action"));
                continue;
            };
            for spec in specs {
                match parse_key(spec) {
                    Some((code, mods)) => map.custom.push((code, mods, action)),
                    None => warnings.push(format!("keys.{name}: cannot parse key '{spec}'")),
                }
            }
        }
        (map, warnings)
    }

    pub fn map(&self, key: &KeyEvent) -> Option<Action> {
        if key.kind == KeyEventKind::Release {
            return None;
        }
        // Terminals report Shift with uppercase letters / BackTab; compare without it there.
        let mut mods = key.modifiers;
        if matches!(key.code, KeyCode::Char(_) | KeyCode::BackTab) {
            mods.remove(KeyModifiers::SHIFT);
        }
        self.custom
            .iter()
            .find(|(c, m, _)| *c == key.code && *m == mods)
            .map(|(_, _, a)| *a)
            .or_else(|| map_key(key))
    }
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
        assert_eq!(k(KeyCode::Char('c'), n), Some(ToggleMark));
        assert_eq!(k(KeyCode::Insert, n), Some(ToggleMark));
        assert_eq!(k(KeyCode::Char('u'), n), Some(UndoRemove));
        assert_eq!(k(KeyCode::Char('C'), s), Some(ClearQueue));
        assert_eq!(k(KeyCode::Char('a'), n), None);
        assert_eq!(k(KeyCode::Char('x'), c), None);
        let mut rel = KeyEvent::new(KeyCode::Char('q'), n);
        rel.kind = KeyEventKind::Release;
        rel.state = KeyEventState::NONE;
        assert_eq!(map_key(&rel), None);
    }

    #[test]
    fn custom_keymap() {
        use std::collections::BTreeMap;
        let n = KeyModifiers::NONE;
        assert_eq!(
            parse_key("ctrl+right"),
            Some((KeyCode::Right, KeyModifiers::CONTROL))
        );
        assert_eq!(parse_key("shift+n"), Some((KeyCode::Char('N'), n)));
        assert_eq!(parse_key("space"), Some((KeyCode::Char(' '), n)));
        assert_eq!(parse_key("+"), Some((KeyCode::Char('+'), n)));
        assert_eq!(
            parse_key("ctrl++"),
            Some((KeyCode::Char('+'), KeyModifiers::CONTROL))
        );
        assert_eq!(parse_key("f5"), Some((KeyCode::F(5), n)));
        assert_eq!(parse_key("insert"), Some((KeyCode::Insert, n)));
        assert_eq!(parse_key("hyper+x"), None);
        assert_eq!(parse_key("xy"), None);

        let mut keys = BTreeMap::new();
        keys.insert(
            "next".to_string(),
            vec!["ctrl+right".to_string(), "]".to_string()],
        );
        keys.insert("bogus".to_string(), vec!["z".to_string()]);
        keys.insert("quit".to_string(), vec!["nope+q".to_string()]);
        let (map, warnings) = Keymap::from_config(&keys);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        let ev = |c, m| KeyEvent::new(c, m);
        assert_eq!(
            map.map(&ev(KeyCode::Right, KeyModifiers::CONTROL)),
            Some(Action::Next)
        );
        assert_eq!(map.map(&ev(KeyCode::Char(']'), n)), Some(Action::Next));
        // Defaults still work.
        assert_eq!(map.map(&ev(KeyCode::Char('n'), n)), Some(Action::Next));
        assert_eq!(map.map(&ev(KeyCode::Right, n)), Some(Action::SeekBy(5)));
        // Shifted letters reported with SHIFT still match.
        let mut keys = BTreeMap::new();
        keys.insert("favorite".to_string(), vec!["shift+y".to_string()]);
        let (map, _) = Keymap::from_config(&keys);
        assert_eq!(
            map.map(&ev(KeyCode::Char('Y'), KeyModifiers::SHIFT)),
            Some(Action::ToggleFavorite)
        );
    }
}
