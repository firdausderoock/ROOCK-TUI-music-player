//! Help overlay: every control, main view and file browser.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;

use super::theme::Theme;
use super::widgets::{fit, overlay, put, width};
use crate::app::App;

/// (keys, description); a key of "" marks a section heading.
pub const CONTROLS: &[(&str, &str)] = &[
    ("", "PLAYBACK"),
    ("Space", "Play / pause"),
    ("x", "Stop"),
    ("Enter", "Play queue item"),
    ("n / p", "Next / previous"),
    ("← h  → l", "Seek -5s / +5s"),
    ("Shift+← H  Shift+→ L", "Seek -30s / +30s"),
    ("+ =  /  -", "Volume up / down"),
    ("m", "Mute"),
    ("s", "Shuffle"),
    ("r", "Repeat off/all/one"),
    ("", "QUEUE"),
    ("↑ k  ↓ j", "Move cursor"),
    ("PgUp PgDn Home End", "Page / jump"),
    ("Ctrl+↑ K  Ctrl+↓ J", "Move item up / down"),
    ("c Ins  d Del", "Mark / remove marked or cursor"),
    ("u  C", "Undo remove / clear (y/n)"),
    ("b", "Favorite"),
    ("", "VIEW"),
    ("o", "Open file browser"),
    ("/", "Search"),
    ("v", "Cycle visualizer"),
    ("f", "Fullscreen visualizer"),
    ("t", "Cycle theme"),
    ("Shift+Tab", "Queue from listening"),
    ("Tab  Shift+Tab", "Switch panel"),
    ("?", "Toggle help"),
    ("Esc", "Close / back"),
    ("q  Ctrl+C", "Quit"),
    ("", "FILE BROWSER"),
    ("↑ k  ↓ j", "Move"),
    ("Enter", "Play file(s) / open folder"),
    ("→ l", "Open folder"),
    ("← h  Backspace", "Parent folder"),
    ("Space", "Select / unselect"),
    ("a  e", "Enqueue / play next selection"),
    ("p", "Add folder (recursive) / selection to playlist"),
    ("A  Ctrl+A", "Select all files"),
    (".", "Show hidden files"),
    ("/", "Filter"),
    ("~  \\", "Home / root (drives)"),
    ("Esc q o", "Close"),
    ("", "LIBRARY (Tab to focus)"),
    ("Enter  → l", "Open / play list from track"),
    ("Esc ← h Backspace", "Back one level"),
    ("a  A", "Enqueue track / all listed"),
    ("e  E", "Play next (E inside playlists)"),
    ("p  P", "Add marked or cursor / all listed to playlist"),
    ("c Ins  u", "Mark track · undo playlist add"),
    ("s", "Sort (All tracks)"),
    ("/", "Search (Enter keep, Esc close)"),
    ("n  r  x Del", "New / rename / delete playlist"),
    ("K  J  D Del", "Move / remove playlist item"),
    ("U", "Remove duplicates from playlist"),
    ("w", "Save queue as playlist (append / replace)"),
    ("e  i", "Export M3U8 / import M3U"),
];

/// Scroll keys while help is open (↑↓ j k PgUp PgDn Home End); other keys do nothing.
pub fn scroll(app: &mut App, key: &KeyEvent) {
    let s = app.help_scroll;
    app.help_scroll = match key.code {
        KeyCode::Up | KeyCode::Char('k') => s.saturating_sub(1),
        KeyCode::Down | KeyCode::Char('j') => s + 1,
        KeyCode::PageUp => s.saturating_sub(10),
        KeyCode::PageDown => s + 10,
        KeyCode::Home => 0,
        KeyCode::End => usize::MAX,
        _ => s,
    }
    .min(app.help_max.get());
}

pub fn render(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    // Geometry per UI_SPEC §4.9 / mockups.py `help_overlay`.
    const KEY_W: usize = 21;
    let (w, h) = (area.width as usize, area.height as usize);
    let rows = CONTROLS.len();
    let cols = if rows > h.saturating_sub(4) && w >= 100 {
        2
    } else {
        1
    };
    let per_col = rows.div_ceil(cols);
    let pw = if cols == 2 {
        w - 2
    } else {
        56.min(w.saturating_sub(2))
    };
    let col_w = if cols == 2 {
        (pw - 5) / 2
    } else {
        pw.saturating_sub(4)
    };
    let ph = (per_col + 2).min(h.saturating_sub(2));
    let pop = Rect::new(
        area.x + ((w - pw) / 2) as u16,
        area.y + ((h - ph) / 2) as u16,
        pw as u16,
        ph as u16,
    );
    let buf = frame.buffer_mut();
    let title = [(" HELP · press ? or Esc to close ", theme.bold(theme.accent))];
    let inner = overlay(buf, pop, &title, theme);
    let view = inner.height as usize;
    // §4.9 is silent on overflow: rows scroll, with a position chip in the bottom border.
    let max = per_col.saturating_sub(view);
    app.help_max.set(max);
    if inner.is_empty() {
        return;
    }
    let top = app.help_scroll.min(max);
    let bg = Style::new().bg(theme.surface);
    if max > 0 {
        let arrows = match (top > 0, top < max) {
            (true, true) => "↑↓",
            (false, _) => "↓ more",
            _ => "↑",
        };
        let chip = format!(" {}–{}/{per_col} {arrows} ", top + 1, top + view);
        let cw = width(&chip);
        if cw + 4 <= pw {
            let x = pop.right() - 2 - cw as u16;
            put(
                buf,
                x,
                pop.bottom() - 1,
                &chip,
                cw,
                theme.bold(theme.accent).patch(bg),
            );
        }
    }
    for (i, (k, d)) in CONTROLS.iter().enumerate() {
        let (c, r) = (i / per_col, i % per_col);
        let Some(r) = r.checked_sub(top).filter(|&r| r < view) else {
            continue;
        };
        let x = pop.x + 2 + (c * (col_w + 1)) as u16;
        let y = inner.y + r as u16;
        if k.is_empty() {
            put(
                buf,
                x,
                y,
                &fit(d, col_w),
                col_w,
                theme.muted().bold().patch(bg),
            );
        } else {
            let kw = (KEY_W - 1).min(col_w);
            put(
                buf,
                x,
                y,
                &fit(k, kw),
                kw,
                theme.bold(theme.accent).patch(bg),
            );
            let dw = col_w.saturating_sub(KEY_W);
            if dw > 0 {
                put(
                    buf,
                    x + KEY_W as u16,
                    y,
                    &fit(d, dw),
                    dw,
                    theme.fg(theme.fg).patch(bg),
                );
            }
        }
    }
}
