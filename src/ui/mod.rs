//! Rendering. Entry point contract: `draw(frame, &App)`; must never panic on any size.
//!
//! Layouts: full (≥ 80x20), compact (smaller), fullscreen visualizer (`app.fullscreen`),
//! and a "terminal too small" notice below 20x5. Overlays: file browser, then help on top.
//! Cover art shows only in the full layout's Now Playing panel; compact has no room for it.
//! The volume readout sits in one fixed cell range in every layout (`vol_rect`); text on its
//! row stops one cell before it (`vol_room`). Overlays may cover it.
//! Library panel (`app.focus == Panel::Library`) replaces the queue in the left column (full
//! layout, widened to 50%) or the whole body (compact). Tab back to the queue to see it.

pub mod artwork;
pub mod file_browser;
pub mod help;
pub mod library;
mod listening;
pub mod theme;
pub mod visualizers;
pub mod widgets;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};

use crate::app::{App, Panel};
use crate::types::{PlayState, RepeatMode, TrackInfo, VisMode};
use theme::Theme;
use widgets::{fit, fmt_dur, hline, put, split_at_sep, width};

pub const MIN_W: u16 = 20;
pub const MIN_H: u16 = 5;
pub const FULL_W: u16 = 80;
pub const FULL_H: u16 = 20;
/// Sidebar from this width (and body ≥ 20 rows); left column 37 instead of 28.
const WIDE_W: u16 = 96;
const SIDEBAR_H: u16 = 8;

const LOGO_BIG: [&str; 5] = [
    "██████   ██████   ██████   ██████ ██   ██",
    "██   ██ ██    ██ ██    ██ ██      ██  ██ ",
    "██████  ██    ██ ██    ██ ██      █████  ",
    "██   ██ ██    ██ ██    ██ ██      ██  ██ ",
    "██   ██  ██████   ██████   ██████ ██   ██",
];
const LOGO_SMALL: [&str; 3] = ["╦═╗╔═╗╔═╗╔═╗╦╔═", "╠╦╝║ ║║ ║║  ╠╩╗", "╩╚═╚═╝╚═╝╚═╝╩ ╩"];
// Last entries drop first on narrow terminals.
const HINTS: [(&str, &str); 7] = [
    ("O", "Open"),
    ("SPACE", "Play"),
    ("TAB", "Library"),
    ("/", "Search"),
    ("?", "Help"),
    ("Q", "Quit"),
    ("V", "Visualizer"),
];
/// Footer while the queue panel has focus; Move and Back drop first. Keys are case-sensitive
/// (`c` mark, `C` clear).
const QUEUE_HINTS: [(&str, &str); 6] = [
    ("d", "Remove"),
    ("c", "Mark"),
    ("u", "Undo"),
    ("C", "Clear"),
    ("K/J", "Move"),
    ("Esc", "Back"),
];

/// Theme for the app's configured name, downgraded to the terminal's color depth.
pub fn current_theme(app: &App) -> Theme {
    Theme::by_name(&app.config.theme).adapt(theme::detected_depth())
}

pub fn draw(frame: &mut Frame, app: &App) {
    draw_with_theme(frame, app, &current_theme(app));
}

/// Same as `draw` with an explicit theme (tests, previews).
pub fn draw_with_theme(frame: &mut Frame, app: &App, theme: &Theme) {
    let area = frame.area();
    if area.is_empty() {
        return;
    }
    // First draw call in every mode: light themes must never show the terminal's own bg.
    frame.render_widget(Block::new().style(theme.base()), area);
    if area.width < MIN_W || area.height < MIN_H {
        frame.render_widget(
            Paragraph::new("Terminal too small — resize to at least 20x5")
                .style(theme.fg(theme.warning))
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }
    if app.fullscreen {
        draw_fullscreen(frame.buffer_mut(), area, app, theme);
    } else if app.focus == Panel::Listening && area.width >= 40 && area.height >= 12 {
        listening::draw(frame, area, app, theme);
    } else if area.width >= FULL_W && area.height >= FULL_H {
        draw_full(frame, area, app, theme);
    } else {
        draw_compact(frame, area, app, theme);
    }
    volume(frame.buffer_mut(), app, theme);
    if let Some(b) = &app.browser {
        file_browser::render(frame, area, b, theme);
    }
    if app.show_help {
        help::render(frame, area, app, theme);
    }
}

/// `VOL 70%`, `VOL 5%`, `VOL 100%`, `VOL MUTE`, left-aligned in a fixed 8-cell field.
const VOL_W: u16 = 8;

/// Where the volume readout goes in every layout: the second-to-last row, ending 2 cells
/// before the right edge. Fixed, so it never moves between screens or volume levels.
pub fn vol_rect(area: Rect) -> Rect {
    Rect::new(
        area.right().saturating_sub(2 + VOL_W),
        area.bottom().saturating_sub(2),
        VOL_W,
        1,
    )
}

/// Width a row starting at (x, y) may use: on the volume row it stops 1 cell before it.
fn vol_room(buf: &Buffer, x: u16, y: u16, w: u16) -> u16 {
    let v = vol_rect(*buf.area());
    if y == v.y {
        w.min(v.x.saturating_sub(x + 1))
    } else {
        w
    }
}

/// Drawn after the layout and before overlays. The blank cells on each side also clear the
/// fullscreen rule under it.
fn volume(buf: &mut Buffer, app: &App, theme: &Theme) {
    let v = vol_rect(*buf.area());
    let (val, st) = if app.config.muted {
        ("MUTE".to_string(), theme.bold(theme.warning))
    } else {
        (
            format!("{}%", app.config.volume.min(100)),
            theme.bold(theme.accent),
        )
    };
    put(
        buf,
        v.x.saturating_sub(1),
        v.y,
        &" ".repeat(10),
        10,
        Style::new(),
    );
    segs(buf, v.x, v.y, &[("VOL ", theme.muted()), (&val, st)]);
}

fn track(app: &App) -> Option<&TrackInfo> {
    app.now_playing
        .as_ref()
        .or_else(|| app.queue.current_track())
        .or_else(|| app.queue.items.get(app.queue_cursor))
}

fn duration(app: &App) -> Option<std::time::Duration> {
    app.stream
        .as_ref()
        .and_then(|s| s.duration)
        .or_else(|| track(app).and_then(|t| t.duration))
}

fn state_icon(app: &App) -> &'static str {
    match app.play_state {
        PlayState::Playing => "▶",
        PlayState::Paused => "❚❚",
        PlayState::Stopped => "■",
    }
}

/// Write styled segments left to right from `x`; returns the x after the last one.
fn segs(buf: &mut Buffer, mut x: u16, y: u16, parts: &[(&str, Style)]) -> u16 {
    for (s, st) in parts {
        x += put(buf, x, y, s, usize::MAX, *st);
    }
    x
}

fn segs_w(parts: &[(&str, Style)]) -> usize {
    parts.iter().map(|(s, _)| width(s)).sum()
}

/// ` LABEL ` at (x, y): a highlight chip when focused, else dim. `right` is right-aligned.
pub(crate) fn section_label(
    buf: &mut Buffer,
    r: Rect,
    label: &str,
    right: Option<(&str, Style)>,
    focused: bool,
    theme: &Theme,
) {
    let w = r.width as usize;
    let rw = right.map_or(0, |(s, _)| width(s) + 1);
    let style = if focused {
        theme.highlight()
    } else {
        theme.muted()
    };
    let chip = format!(" {} ", fit(label, w.saturating_sub(rw + 2)));
    put(buf, r.x, r.y, &chip, w, style);
    if let Some((s, st)) = right {
        let sw = width(s) as u16;
        if sw < r.width {
            put(buf, r.right() - sw, r.y, s, sw as usize, st);
        }
    }
}

/// Outer frame sides, plus full-width `├─┤` rules at `rules` rows. Rows 0 and H−1 are drawn by
/// `header` and `footer`.
fn outer_frame(buf: &mut Buffer, a: Rect, rules: &[u16], theme: &Theme) {
    let st = theme.fg(theme.rule);
    let (r, b) = (a.right() - 1, a.bottom() - 1);
    for y in a.y + 1..b {
        put(buf, a.x, y, "│", 1, st);
        put(buf, r, y, "│", 1, st);
    }
    for &y in rules {
        put(buf, a.x, y, "├", 1, st);
        hline(buf, a.x + 1, y, a.width - 2, "─", st);
        put(buf, r, y, "┤", 1, st);
    }
}

/// `╭─ ◈ R O O C K ─ tagline ──── ▶ PLAYING / ⇄ SHUF / ↻ OFF ─ ● OFFLINE ─╮` (§4.1).
fn header(buf: &mut Buffer, a: Rect, app: &App, theme: &Theme) {
    let rule = theme.fg(theme.rule);
    hline(buf, a.x, a.y, a.width, "─", rule);
    put(buf, a.x, a.y, "╭", 1, rule);
    put(buf, a.right() - 1, a.y, "╮", 1, rule);
    let state = match app.play_state {
        PlayState::Playing => "▶ PLAYING",
        PlayState::Paused => "❚❚ PAUSED",
        PlayState::Stopped => "■ STOPPED",
    };
    let repeat = match app.queue.repeat {
        RepeatMode::Off => "↻ OFF",
        RepeatMode::All => "↻ ALL",
        RepeatMode::One => "↻ ONE",
    };
    let on = |b: bool| {
        if b {
            theme.fg(theme.accent2)
        } else {
            theme.muted()
        }
    };
    let (sp, sep) = ((" ", Style::new()), (" / ", theme.muted()));
    let tag = format!(" {} ", crate::TAGLINE);
    // `drop` = how many optional parts are gone, in order: OFFLINE, tagline, repeat, shuffle;
    // 5 = also the unspaced brand. The play state and NO AUDIO never drop.
    for drop in 0..=5 {
        let brand = if drop < 5 {
            " ◈ R O O C K "
        } else {
            " ◈ ROOCK "
        };
        let mut left = vec![(brand, theme.bold(theme.accent))];
        if drop < 2 {
            left.extend([("─", rule), (tag.as_str(), theme.muted())]);
        }
        let mut right = vec![sp, (state, theme.bold(theme.accent))];
        if drop < 4 {
            right.extend([sep, ("⇄ SHUF", on(app.queue.shuffle))]);
        }
        if drop < 3 {
            right.extend([sep, (repeat, on(app.queue.repeat != RepeatMode::Off))]);
        }
        right.push(sp);
        if !app.audio_ok {
            right.extend([
                ("─", rule),
                sp,
                ("⚠ NO AUDIO", theme.bold(theme.warning)),
                sp,
            ]);
        } else if drop < 1 {
            right.extend([
                ("─", rule),
                sp,
                ("●", theme.fg(theme.accent2)),
                (" OFFLINE", theme.muted()),
                sp,
            ]);
        }
        let (lw, rw) = (segs_w(&left), segs_w(&right));
        if 2 + lw + 1 + rw + 2 <= a.width as usize || drop == 5 {
            segs(buf, a.x + 2, a.y, &left);
            let rx = (a.right() - 2).saturating_sub(rw as u16).max(a.x + 1);
            segs(buf, rx, a.y, &right);
            return;
        }
    }
}

/// `╰─ [O] Open [SPACE] Play … ──╯` (§4.8): hints drop from the end until they fit. A focused
/// queue shows its own keys.
fn footer(buf: &mut Buffer, a: Rect, app: &App, theme: &Theme) {
    let (y, rule) = (a.bottom() - 1, theme.fg(theme.rule));
    hline(buf, a.x, y, a.width, "─", rule);
    put(buf, a.x, y, "╰", 1, rule);
    put(buf, a.right() - 1, y, "╯", 1, rule);
    let queue = app.focus == Panel::Queue && !app.fullscreen;
    let marked = if queue { app.queue_marked().len() } else { 0 };
    let mark = format!("Mark ✓{marked}");
    let mut hints: Vec<(&str, &str)> = if queue {
        QUEUE_HINTS.to_vec()
    } else {
        HINTS.to_vec()
    };
    // The compact layout has no queue title row, so the mark count rides on the Mark hint.
    if marked > 0 {
        hints[1].1 = &mark;
    }
    let room = (a.width as usize).saturating_sub(6);
    let mut used = 0;
    let mut x = a.x + 3;
    for (i, (k, d)) in hints.iter().enumerate() {
        let gap = (i > 0) as usize;
        let n = gap + width(k) + 2 + 1 + width(d);
        if used + n > room {
            break;
        }
        x += put(buf, x, y, &" ".repeat(gap), gap, Style::new());
        x += put(buf, x, y, &format!("[{k}]"), n, theme.bold(theme.accent));
        x += put(buf, x, y, &format!(" {d}"), n, theme.muted());
        used += n;
    }
    if used > 0 {
        put(buf, a.x + 2, y, " ", 1, Style::new());
        put(buf, x, y, " ", 1, Style::new());
    }
}

/// Row 1 `01:42 ━━━━●──── 04:03`; row 2 `12 / 248   ⏮   ⏸   ⏭` (§4.6). A row on the volume
/// row stops before the volume.
fn transport(buf: &mut Buffer, x: u16, y: u16, w: u16, app: &App, theme: &Theme, two: bool) {
    let full_w = w;
    let w = vol_room(buf, x, y, w);
    let dur = duration(app);
    let (el, tot) = (
        fmt_dur(app.position),
        dur.map(fmt_dur).unwrap_or_else(|| "--:--".into()),
    );
    let mut cx = x + put(buf, x, y, &el, w as usize, theme.bold(theme.accent));
    let bw = (w as usize).saturating_sub(width(&el) + width(&tot) + 2);
    if bw >= 3 {
        let ratio = match dur {
            Some(d) if !d.is_zero() => {
                (app.position.as_secs_f64() / d.as_secs_f64()).clamp(0.0, 1.0)
            }
            _ => 0.0,
        };
        let knob = ((ratio * (bw - 1) as f64).round() as usize).min(bw - 1);
        cx += 1;
        cx += put(buf, cx, y, &"━".repeat(knob), knob, theme.fg(theme.accent));
        cx += put(buf, cx, y, "●", 1, theme.bold(theme.accent2));
        put(
            buf,
            cx,
            y,
            &"─".repeat(bw - 1 - knob),
            bw,
            theme.fg(theme.rule),
        );
    }
    let tw = width(&tot) as u16;
    if width(&el) as u16 + 1 + tw <= w {
        put(buf, x + w - tw, y, &tot, tw as usize, theme.muted());
    }
    if !two {
        return;
    }
    let y = y + 1;
    let room = vol_room(buf, x, y, full_w);
    let n = app
        .queue
        .current
        .map(|i| (i + 1).to_string())
        .unwrap_or_else(|| "–".into());
    let len = format!(" / {}", app.queue.items.len());
    let mut lw = (width(&n) + width(&len)) as u16;
    if lw <= room {
        let pos = [
            (n.as_str(), theme.bold(theme.fg)),
            (len.as_str(), theme.muted()),
        ];
        segs(buf, x, y, &pos);
    } else {
        lw = 0;
    }
    // Centred on the whole row, not the part left of the volume, so the glyphs line up with
    // the progress bar above.
    let mid = x + full_w.saturating_sub(7) / 2;
    if mid > x + lw && mid + 7 <= x + room {
        let play = if app.play_state == PlayState::Playing {
            "⏸"
        } else {
            "▶"
        };
        let gap = ("   ", Style::new());
        segs(
            buf,
            mid,
            y,
            &[
                ("⏮", theme.fg(theme.fg)),
                gap,
                (play, theme.bold(theme.accent)),
                gap,
                ("⏭", theme.fg(theme.fg)),
            ],
        );
    }
}

/// `› message` (§4.7).
fn status_row(buf: &mut Buffer, x: u16, y: u16, w: u16, s: &str, theme: &Theme) {
    let w = vol_room(buf, x, y, w) as usize;
    put(buf, x, y, "›", w, theme.bold(theme.accent2));
    put(
        buf,
        x + 2,
        y,
        &fit(s, w.saturating_sub(2)),
        w.saturating_sub(2),
        theme.fg(theme.fg),
    );
}

/// Library is at the top level with no search or prompt: the sidebar grid can show it.
fn lib_at_views(app: &App) -> bool {
    app.library.at_views()
}

fn draw_full(frame: &mut Frame, a: Rect, app: &App, theme: &Theme) {
    let status = status_text(app);
    let body_h = a.height - if status.is_some() { 7 } else { 5 };
    let body_y = a.y + 1;
    let rule1 = body_y + body_h;
    let (ix, iw) = (a.x + 2, a.width - 4);
    let buf = frame.buffer_mut();
    if let Some(s) = &status {
        outer_frame(buf, a, &[rule1, rule1 + 3], theme);
        status_row(buf, ix, rule1 + 4, iw, s, theme);
    } else {
        outer_frame(buf, a, &[rule1], theme);
    }
    header(buf, a, app, theme);
    footer(buf, a, app, theme);
    transport(buf, ix, rule1 + 1, iw, app, theme, true);

    let lib = app.focus == Panel::Library;
    let l = if lib {
        (iw - 2) / 2
    } else if a.width >= WIDE_W {
        37
    } else {
        28
    };
    let left = Rect::new(ix, body_y, l, body_h);
    let main = Rect::new(ix + l + 2, body_y, iw - l - 2, body_h);

    let sidebar = a.width >= WIDE_W && body_h >= 20;
    let in_sidebar = lib && sidebar && lib_at_views(app);
    let list = if sidebar {
        let r = Rect {
            height: SIDEBAR_H,
            ..left
        };
        library::sidebar(buf, r, &app.library, theme, in_sidebar);
        Rect {
            y: left.y + SIDEBAR_H,
            height: left.height - SIDEBAR_H,
            ..left
        }
    } else {
        left
    };
    if lib && !in_sidebar {
        library::render(frame, list, &app.library, theme, true);
    } else {
        queue_section(frame.buffer_mut(), list, app, theme);
    }

    let np_h = if body_h >= 22 { 12 } else { 6 };
    let np = Rect {
        height: np_h,
        ..main
    };
    if app.queue.items.is_empty() && track(app).is_none() {
        welcome(frame, np, theme);
    } else {
        now_playing(frame, np, app, theme, np_h == 12);
    }
    let rule = theme.fg(theme.rule);
    hline(
        frame.buffer_mut(),
        main.x,
        main.y + np_h,
        main.width,
        "─",
        rule,
    );
    let vis = Rect {
        y: main.y + np_h + 1,
        height: body_h - np_h - 1,
        ..main
    };
    vis_section(frame.buffer_mut(), vis, app, theme);
}

fn draw_compact(frame: &mut Frame, a: Rect, app: &App, theme: &Theme) {
    // Collapse order (§2.5): status row needs H ≥ 8, transport row 2 + its rule H ≥ 10.
    let status = status_text(app).filter(|_| a.height >= 8);
    let two = a.height >= 10;
    let body_y = a.y + 2 + status.is_some() as u16;
    let t1 = a.bottom() - if two { 3 } else { 2 };
    let body_h = (t1 - two as u16).saturating_sub(body_y);
    let (ix, iw) = (a.x + 2, a.width - 4);
    let buf = frame.buffer_mut();
    let rules = [t1 - 1];
    outer_frame(buf, a, if two { &rules } else { &[] }, theme);
    header(buf, a, app, theme);
    footer(buf, a, app, theme);
    transport(buf, ix, t1, iw, app, theme, two);
    if let Some(s) = &status {
        status_row(buf, ix, a.y + 2, iw, s, theme);
    }
    let y = a.y + 1;
    match track(app) {
        Some(t) => {
            let mut x = ix;
            if app.now_playing_favorite {
                x += put(buf, x, y, "♥ ", 2, theme.bold(theme.accent));
            }
            let now = match &t.artist {
                Some(ar) => format!("{} — {ar}", t.title),
                None => t.title.clone(),
            };
            let room = (iw - (x - ix)) as usize;
            put(buf, x, y, &fit(&now, room), room, theme.bold(theme.fg));
        }
        None => {
            let s = fit("Nothing playing · press O to open files", iw as usize);
            put(buf, ix, y, &s, iw as usize, theme.muted());
        }
    }
    let (q, s) = if body_h < 6 {
        (body_h, 0)
    } else {
        (body_h / 2, body_h - body_h / 2)
    };
    let list = Rect::new(ix, body_y, iw, q);
    if app.focus == Panel::Library {
        library::render(frame, list, &app.library, theme, true);
    } else {
        queue_list(frame.buffer_mut(), list, app, theme);
    }
    if s > 0 {
        let mut r = Rect::new(ix, body_y + q, iw, s);
        let buf = frame.buffer_mut();
        // No label row here (§2.5), so focus would be invisible: lend the top vis row to the chip.
        if app.focus == Panel::Visualizer {
            section_label(buf, r, &vis_label(app), None, true, theme);
            r.y += 1;
            r.height -= 1;
        }
        visualizers::render(buf, r, &app.vis, app.vis_mode, theme, false);
    }
}

fn vis_label(app: &App) -> String {
    let l = app.vis_mode.label();
    match app.vis_mode {
        VisMode::Spectrum | VisMode::Mirror | VisMode::Circular | VisMode::Waterfall => {
            format!("{l} / FFT {}", app.config.fft_size)
        }
        VisMode::Orbit | VisMode::Waveform | VisMode::Oscilloscope => l.into(),
    }
}

/// Label row (` SPECTRUM / FFT 4096 ` … `● LIVE`) and the visualizer below it (§4.5).
fn vis_section(buf: &mut Buffer, r: Rect, app: &App, theme: &Theme) {
    if r.is_empty() {
        return;
    }
    let live = if app.play_state == PlayState::Playing {
        ("● LIVE", theme.fg(theme.accent2))
    } else {
        ("● IDLE", theme.muted())
    };
    let focused = app.focus == Panel::Visualizer;
    section_label(buf, r, &vis_label(app), Some(live), focused, theme);
    let bars = Rect {
        y: r.y + 1,
        height: r.height - 1,
        ..r
    };
    visualizers::render(buf, bars, &app.vis, app.vis_mode, theme, true);
}

fn draw_fullscreen(buf: &mut Buffer, a: Rect, app: &App, theme: &Theme) {
    let vis = Rect::new(a.x + 1, a.y, a.width - 2, a.height - 2);
    visualizers::render(buf, vis, &app.vis, app.vis_mode, theme, true);
    let y = a.bottom() - 1;
    hline(buf, a.x, y - 1, a.width, "─", theme.fg(theme.rule));
    let title = track(app)
        .map(|t| match &t.artist {
            Some(ar) => format!("{} — {ar}", t.title),
            None => t.title.clone(),
        })
        .unwrap_or_else(|| "Nothing playing".into());
    let time = format!(
        "{} {} / {}",
        state_icon(app),
        fmt_dur(app.position),
        duration(app).map(fmt_dur).unwrap_or_else(|| "--:--".into())
    );
    let label = vis_label(app);
    let (key, muted) = (theme.bold(theme.accent), theme.muted());
    let right = [
        (label.as_str(), muted),
        ("  ", Style::new()),
        ("[F]", key),
        (" exit  ", muted),
        ("[V]", key),
        (" mode ", muted),
    ];
    let w = a.width as usize;
    let show_right = width(&time) + segs_w(&right) + 3 <= w;
    let rw = if show_right { segs_w(&right) } else { 0 };
    let room = w.saturating_sub(width(&time) + 3 + rw + 1);
    let x = segs(
        buf,
        a.x,
        y,
        &[
            (" ", Style::new()),
            (time.as_str(), key),
            ("  ", Style::new()),
        ],
    );
    put(buf, x, y, &fit(&title, room), room, theme.fg(theme.fg));
    if show_right {
        segs(buf, a.right() - rw as u16, y, &right);
    }
}

fn status_text(app: &App) -> Option<String> {
    if app.confirm_clear {
        let keep = if app.queue.current_track().is_some() {
            ", keep the playing track"
        } else {
            ""
        };
        let n = app.clearable();
        let s = if n == 1 { "" } else { "s" };
        return Some(format!("Clear queue: remove {n} song{s}{keep}? (y/n)"));
    }
    let scan = app
        .scanning
        .map(|(v, f)| format!("⟳ Scanning… {v} visited · {f} found"));
    match (scan, &app.status) {
        (Some(a), Some(b)) => Some(format!("{a}  ·  {b}")),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b.clone()),
        (None, None) => None,
    }
}

/// Logo, `Press O to open files`, tagline, author; centred (§4.10).
fn welcome(frame: &mut Frame, area: Rect, theme: &Theme) {
    let w = area.width as usize;
    let logo: &[&str] = if w >= width(LOGO_BIG[0]) && area.height >= 10 {
        &LOGO_BIG
    } else if w >= width(LOGO_SMALL[0]) && area.height >= 7 {
        &LOGO_SMALL
    } else {
        &["R O O C K"]
    };
    let n = logo.len().max(1);
    let mut lines: Vec<Line> = logo
        .iter()
        .enumerate()
        .map(|(i, l)| Line::styled(*l, theme.bold(theme.grad(i as f32 / n as f32))))
        .collect();
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::styled("Press ", theme.fg(theme.fg)),
        Span::styled("O", theme.bold(theme.accent)),
        Span::styled(" to open files", theme.fg(theme.fg)),
    ]));
    lines.push(Line::styled(
        fit(crate::TAGLINE, w),
        theme.fg(theme.accent2),
    ));
    lines.push(Line::styled(format!("by {}", crate::AUTHOR), theme.muted()));
    // Drop the logo first when the area is short, so the text always shows.
    let extra = lines.len().saturating_sub(area.height as usize);
    let lines: Vec<Line> = lines.into_iter().skip(extra.min(n + 1)).collect();
    let h = lines.len() as u16;
    let top = area.y + area.height.saturating_sub(h) / 2;
    let r = Rect {
        y: top,
        height: area.bottom().saturating_sub(top),
        ..area
    };
    frame.render_widget(Paragraph::new(lines).centered(), r);
}

/// ` QUEUE · n ` label (chip when focused) and the queue rows.
fn queue_section(buf: &mut Buffer, r: Rect, app: &App, theme: &Theme) {
    if r.is_empty() {
        return;
    }
    let label = format!("QUEUE · {}", app.queue.items.len());
    let marked = app.queue_marked().len();
    let marks = format!("✓{marked} marked");
    let right = (marked > 0).then(|| (marks.as_str(), theme.fg(theme.accent)));
    section_label(buf, r, &label, right, app.focus == Panel::Queue, theme);
    let rows = Rect {
        y: r.y + 1,
        height: r.height - 1,
        ..r
    };
    queue_list(buf, rows, app, theme);
}

/// List rows per §4.2: `▶ ` or 2 spaces, `title — artist`, right-aligned duration.
fn queue_list(buf: &mut Buffer, area: Rect, app: &App, theme: &Theme) {
    let (h, w) = (area.height as usize, area.width as usize);
    let len = app.queue.items.len();
    if h == 0 || w == 0 {
        return;
    }
    if len == 0 {
        let s = fit("  Queue is empty · press O to open files", w);
        put(buf, area.x, area.y, &s, w, theme.muted());
        return;
    }
    let cursor = app.queue_cursor.min(len - 1);
    let off = cursor.saturating_sub(h - 1);
    for (row, (i, t)) in app
        .queue
        .items
        .iter()
        .enumerate()
        .skip(off)
        .take(h)
        .enumerate()
    {
        let y = area.y + row as u16;
        let cur = app.queue.current == Some(i);
        let marked = app.queue_marks.contains(&t.path);
        let dur = t.duration.map(fmt_dur).unwrap_or_default();
        let text = match &t.artist {
            Some(a) => format!("{} — {a}", t.title),
            None => t.title.clone(),
        };
        let room = w.saturating_sub(2 + width(&dur) + 1);
        let (ts, ds) = if i == cursor && app.focus == Panel::Queue {
            let hl = theme.highlight();
            buf.set_style(
                Rect {
                    y,
                    height: 1,
                    ..area
                },
                hl,
            );
            (hl, hl)
        } else if cur || marked {
            (theme.bold(theme.accent), theme.muted())
        } else {
            (theme.fg(theme.fg), theme.muted())
        };
        let mark = match (marked, cur) {
            (true, true) => "✓▶",
            (true, false) => "✓ ",
            (false, true) => "▶ ",
            (false, false) => "  ",
        };
        put(buf, area.x, y, mark, w, ts);
        put(buf, area.x + 2, y, &fit(&text, room), room, ts);
        let dw = width(&dur) as u16;
        if dw + 3 <= area.width {
            put(buf, area.right() - dw, y, &dur, dw as usize, ds);
        }
    }
}

fn tech_line(app: &App, t: Option<&TrackInfo>) -> String {
    let mut parts = Vec::new();
    let (codec, rate, ch, bits) = match (&app.stream, t) {
        (Some(s), _) => (
            Some(s.codec.clone()),
            Some(s.sample_rate),
            Some(s.channels),
            s.bit_depth,
        ),
        (None, Some(t)) => (t.codec.clone(), t.sample_rate, t.channels, t.bit_depth),
        (None, None) => (None, None, None, None),
    };
    if let Some(c) = codec.filter(|c| !c.is_empty()) {
        parts.push(c.to_uppercase());
    }
    if let Some(r) = rate.filter(|r| *r > 0) {
        parts.push(format!("{:.1} kHz", r as f64 / 1000.0));
    }
    if let Some(b) = bits {
        parts.push(format!("{b}-bit"));
    }
    match ch {
        Some(1) => parts.push("mono".into()),
        Some(2) => parts.push("stereo".into()),
        Some(n) if n > 0 => parts.push(format!("{n}ch")),
        _ => {}
    }
    if let Some(k) = t.and_then(|t| t.bitrate_kbps) {
        parts.push(format!("{k} kbps"));
    }
    parts.join(" · ")
}

fn now_playing(frame: &mut Frame, text: Rect, app: &App, theme: &Theme, tall: bool) {
    let (x, y, w) = (text.x, text.y, text.width as usize);
    let buf = frame.buffer_mut();
    let muted = theme.muted();
    put(buf, x, y, &fit("NOW PLAYING", w), w, muted);
    let Some(t) = track(app) else {
        put(buf, x, y + 2, &fit("Nothing playing", w), w, muted);
        put(buf, x, y + 3, &fit("Press O to open files", w), w, muted);
        return;
    };
    let ty = y + if tall { 2 } else { 1 };
    let mut tx = x;
    if app.now_playing_favorite {
        tx += put(buf, tx, ty, "♥ ", w, theme.bold(theme.accent));
    }
    let room = w.saturating_sub((tx - x) as usize);
    put(
        buf,
        tx,
        ty,
        &fit(&t.title, room),
        room,
        theme.bold(theme.fg),
    );
    let artist = t.artist.as_deref().unwrap_or("Unknown artist");
    let album = match (&t.album, t.year) {
        (Some(a), Some(yr)) => format!("{a} ({yr})"),
        (Some(a), None) => a.clone(),
        (None, Some(yr)) => format!("({yr})"),
        (None, None) => String::new(),
    };
    let (tech1, tech2) = split_at_sep(&tech_line(app, Some(t)), " · ", w);
    let fg = theme.fg(theme.fg);
    let tech_y = if tall {
        put(buf, x, y + 3, &fit(artist, w), w, fg);
        put(buf, x, y + 4, &fit(&album, w), w, muted);
        y + 6
    } else {
        let s = if album.is_empty() {
            artist.to_string()
        } else {
            format!("{artist} · {album}")
        };
        put(buf, x, y + 2, &fit(&s, w), w, fg);
        y + 3
    };
    put(buf, x, tech_y, &tech1, w, muted);
    put(buf, x, tech_y + 1, &tech2, w, muted);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use ratatui::{Terminal, backend::TestBackend};

    /// Rows (text) holding at least one highlight-bg cell, compact 50x15.
    fn highlighted_rows(focus: Panel) -> Vec<String> {
        let mut app = App::new(Config::default());
        app.focus = focus;
        let theme = Theme::by_name("aura");
        let mut term = Terminal::new(TestBackend::new(50, 15)).unwrap();
        term.draw(|f| draw_with_theme(f, &app, &theme)).unwrap();
        let buf = term.backend().buffer();
        (0..15)
            .filter(|&y| (0..50).any(|x| buf[(x, y)].bg == theme.highlight_bg))
            .map(|y| (0..50).map(|x| buf[(x, y)].symbol()).collect())
            .collect()
    }

    #[test]
    fn compact_visualizer_focus_is_visible() {
        let rows = highlighted_rows(Panel::Visualizer);
        assert!(rows.len() == 1 && rows[0].contains(" ORBIT "), "{rows:?}");
        // Unfocused keeps the §2.5 mockup: no label row.
        assert!(
            highlighted_rows(Panel::Queue)
                .iter()
                .all(|r| !r.contains("ORBIT"))
        );
    }
}
