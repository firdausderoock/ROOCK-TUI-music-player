//! Help overlay: every control, main view and file browser.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};

use super::theme::Theme;
use super::widgets::{centered, fit};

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
    ("d  Del", "Remove from queue"),
    ("b", "Favorite"),
    ("", "VIEW"),
    ("o", "Open file browser"),
    ("/", "Search"),
    ("v", "Cycle visualizer"),
    ("f", "Fullscreen visualizer"),
    ("t", "Cycle theme"),
    ("c", "Cycle artwork style"),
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
    ("a", "Add selection to queue"),
    ("A  Ctrl+A", "Select all files"),
    (".", "Show hidden files"),
    ("/", "Filter"),
    ("~  \\", "Home / root (drives)"),
    ("Esc q o", "Close"),
    ("", "LIBRARY (Tab to focus)"),
    ("Enter  → l", "Open / play list from track"),
    ("Esc ← h Backspace", "Back one level"),
    ("a  A", "Enqueue track / all listed"),
    ("p", "Add track to playlist"),
    ("s", "Sort (All tracks)"),
    ("/", "Search (Enter keep, Esc close)"),
    ("n  r  x Del", "New / rename / delete playlist"),
    ("K  J  D Del", "Move / remove playlist item"),
    ("w", "Save queue as playlist"),
    ("e  i", "Export M3U8 / import M3U"),
];

pub fn render(frame: &mut Frame, area: Rect, theme: &Theme) {
    const KEY_W: usize = 21;
    const COL_W: usize = KEY_W + 28;
    let rows = CONTROLS.len();
    let inner_h = area.height.saturating_sub(2) as usize;
    let cols = if rows > inner_h && area.width as usize >= COL_W * 2 + 3 {
        2
    } else {
        1
    };
    let per_col = rows.div_ceil(cols);
    let pop = centered(
        area,
        (COL_W * cols + 2 + cols - 1) as u16,
        (per_col + 2) as u16,
    );
    if pop.width < 4 || pop.height < 3 {
        return;
    }
    frame.render_widget(Clear, pop);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(theme.fg(theme.accent))
        .style(theme.base())
        .title(Span::styled(
            " HELP · press ? or Esc to close ",
            theme.fg(theme.accent).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(pop);
    frame.render_widget(block, pop);
    let col_w = (inner.width as usize + 1) / cols;
    for (c, chunk) in CONTROLS.chunks(per_col.max(1)).enumerate() {
        let lines: Vec<Line> = chunk
            .iter()
            .map(|(k, d)| {
                if k.is_empty() {
                    Line::styled(
                        fit(d, col_w),
                        theme.fg(theme.accent2).add_modifier(Modifier::BOLD),
                    )
                } else {
                    let key = fit(k, KEY_W.min(col_w));
                    let pad = KEY_W.saturating_sub(super::widgets::width(&key));
                    Line::from(vec![
                        Span::styled(format!("{key}{}", " ".repeat(pad)), theme.fg(theme.accent)),
                        Span::styled(fit(d, col_w.saturating_sub(KEY_W)), theme.fg(theme.fg)),
                    ])
                }
            })
            .collect();
        let x = inner.x.saturating_add((c * col_w) as u16);
        let r = Rect {
            x,
            width: (col_w as u16).min(inner.right().saturating_sub(x)),
            ..inner
        };
        frame.render_widget(Paragraph::new(lines), r);
    }
}
