//! Rendering (tui-owned). Entry point contract: `draw(frame, &App)`; must never panic on any size.
//!
//! Layouts: full (≥ 80x20), compact (smaller), fullscreen visualizer (`app.fullscreen`),
//! and a "terminal too small" notice below 20x5. Overlays: file browser, then help on top.
//! Cover art shows only in the full layout's Now Playing panel; compact has no room for it.
//! Library panel (`app.focus == Panel::Library`) replaces the queue in the left column (full
//! layout, widened to 50%) or the whole body (compact). Tab back to the queue to see it.

pub mod artwork;
pub mod file_browser;
pub mod help;
pub mod library;
pub mod theme;
pub mod visualizers;
pub mod widgets;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph, Wrap};

use crate::app::{App, Panel};
use crate::types::{ArtMode, PlayState, RepeatMode, TrackInfo};
use theme::Theme;
use widgets::{fit, fmt_dur, width};

pub const MIN_W: u16 = 20;
pub const MIN_H: u16 = 5;
pub const FULL_W: u16 = 80;
pub const FULL_H: u16 = 20;

const LOGO_BIG: [&str; 5] = [
    "██████   ██████   ██████   ██████ ██   ██",
    "██   ██ ██    ██ ██    ██ ██      ██  ██ ",
    "██████  ██    ██ ██    ██ ██      █████  ",
    "██   ██ ██    ██ ██    ██ ██      ██  ██ ",
    "██   ██  ██████   ██████   ██████ ██   ██",
];
const LOGO_SMALL: [&str; 3] = ["╦═╗╔═╗╔═╗╔═╗╦╔═", "╠╦╝║ ║║ ║║  ╠╩╗", "╩╚═╚═╝╚═╝╚═╝╩ ╩"];
const VINYL: [&str; 5] = [
    "  ▄▄███▄▄  ",
    " ██▀   ▀██ ",
    "██   ●   ██",
    " ██▄   ▄██ ",
    "  ▀▀███▀▀  ",
];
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
        draw_fullscreen(frame, area, app, theme);
    } else if area.width >= FULL_W && area.height >= FULL_H {
        draw_full(frame, area, app, theme);
    } else {
        draw_compact(frame, area, app, theme);
    }
    if let Some(b) = &app.browser {
        file_browser::render(frame, area, b, theme);
    }
    if app.show_help {
        help::render(frame, area, theme);
    }
}

fn panel(title: &str, focused: bool, theme: &Theme) -> Block<'static> {
    let c = if focused { theme.accent } else { theme.border };
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(theme.fg(c))
        .title(Span::styled(
            format!(" {title} "),
            theme
                .fg(if focused { theme.accent } else { theme.accent2 })
                .add_modifier(Modifier::BOLD),
        ))
}

fn track(app: &App) -> Option<&TrackInfo> {
    app.now_playing
        .as_ref()
        .or_else(|| app.queue.current_track())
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

fn volume_text(app: &App) -> String {
    if app.config.muted {
        "MUTE".into()
    } else {
        format!("VOL {}%", app.config.volume.min(100))
    }
}

fn header(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let w = area.width as usize;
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
    let mut badges: Vec<(String, ratatui::style::Style)> = Vec::new();
    if !app.audio_ok {
        badges.push((
            "⚠ NO AUDIO".into(),
            theme.fg(theme.warning).add_modifier(Modifier::BOLD),
        ));
    }
    badges.push((volume_text(app), theme.fg(theme.fg)));
    let on = |b: bool| theme.fg(if b { theme.accent2 } else { theme.dim });
    badges.push((repeat.into(), on(app.queue.repeat != RepeatMode::Off)));
    badges.push(("⇄ SHUF".into(), on(app.queue.shuffle)));
    badges.push((state.into(), theme.fg(theme.accent)));
    let brand = " R O O C K ";
    let tagline = format!("  {}", crate::TAGLINE);
    // Drop low-priority badges (end of list) until brand + badges fit.
    let badge_w = |b: &[(String, _)]| b.iter().map(|(s, _)| width(s) + 2).sum::<usize>();
    while !badges.is_empty() && width(brand) + badge_w(&badges) > w {
        badges.pop();
    }
    let show_tag = width(brand) + width(&tagline) + badge_w(&badges) < w;
    let mut left = vec![Span::styled(
        brand,
        theme.fg(theme.accent).add_modifier(Modifier::BOLD),
    )];
    if show_tag {
        left.push(Span::styled(tagline, theme.fg(theme.dim)));
    }
    frame.render_widget(Paragraph::new(Line::from(left)), area);
    let right: Vec<Span> = badges
        .into_iter()
        .rev()
        .flat_map(|(s, st)| [Span::styled(s, st), Span::raw("  ")])
        .collect();
    frame.render_widget(Paragraph::new(Line::from(right).right_aligned()), area);
}

fn draw_full(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let extra = status_text(app).is_some() as u16;
    let [head, body, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(4 + extra),
    ])
    .areas(area);
    header(frame, head, app, theme);
    let lib = app.focus == Panel::Library;
    let [left, right] = Layout::horizontal([
        // Empty queue: widen the panel so the big welcome logo fits at 80 columns.
        // Library focused: wider so its title/artist/album columns fit.
        Constraint::Percentage(if lib {
            50
        } else if app.queue.items.is_empty() {
            56
        } else {
            40
        }),
        Constraint::Fill(1),
    ])
    .areas(body);
    if lib {
        library::render(frame, left, &app.library, theme, true);
    } else {
        let qblock = panel(
            &format!("QUEUE · {}", app.queue.items.len()),
            app.focus == Panel::Queue,
            theme,
        );
        let qi = qblock.inner(left);
        frame.render_widget(qblock, left);
        if app.queue.items.is_empty() {
            welcome(frame, qi, theme);
        } else {
            queue_list(frame, qi, app, theme);
        }
    }
    // Taller Now Playing panel gives the cover more rows when the body has room.
    let np_h = if cover(app).is_some() && body.height >= 24 {
        11
    } else {
        7
    };
    let [np, vis] = Layout::vertical([Constraint::Length(np_h), Constraint::Fill(1)]).areas(right);
    let nb = panel("NOW PLAYING", false, theme);
    let ni = nb.inner(np);
    frame.render_widget(nb, np);
    now_playing(frame, ni, app, theme);
    let live = if app.vis.active { " ● LIVE " } else { "" };
    let vb = panel(app.vis_mode.label(), app.focus == Panel::Visualizer, theme)
        .title_top(Line::styled(live, theme.fg(theme.accent2)).right_aligned());
    let vi = vb.inner(vis);
    frame.render_widget(vb, vis);
    visualizers::render(frame.buffer_mut(), vi, &app.vis, app.vis_mode, theme);
    let fb = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(theme.fg(theme.border));
    let fi = fb.inner(foot);
    frame.render_widget(fb, foot);
    let mut lines = Vec::new();
    if let Some(s) = status_text(app) {
        lines.push(Line::styled(
            fit(&s, fi.width as usize),
            theme.fg(theme.accent2),
        ));
    }
    lines.push(progress_line(app, theme, fi.width as usize));
    lines.push(hints_line(theme, fi.width as usize));
    frame.render_widget(Paragraph::new(lines), fi);
}

fn draw_compact(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let status = status_text(app);
    let [head, st, np, body, prog, hints] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(status.is_some() as u16),
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);
    header(frame, head, app, theme);
    if let Some(s) = status {
        frame.render_widget(
            Paragraph::new(Line::styled(
                fit(&s, st.width as usize),
                theme.fg(theme.accent2),
            )),
            st,
        );
    }
    let heart = if app.now_playing_favorite { "♥ " } else { "" };
    let now = match track(app) {
        Some(t) => format!(
            "{} {heart}{}{}",
            state_icon(app),
            t.title,
            t.artist
                .as_ref()
                .map(|a| format!(" — {a}"))
                .unwrap_or_default()
        ),
        None => "Nothing playing · press O to open files".into(),
    };
    frame.render_widget(
        Paragraph::new(Line::styled(
            fit(&now, np.width as usize),
            theme.fg(theme.fg).add_modifier(Modifier::BOLD),
        )),
        np,
    );
    if !body.is_empty() {
        if app.focus == Panel::Library {
            library::render(frame, body, &app.library, theme, true);
        } else if app.queue.items.is_empty() {
            welcome(frame, body, theme);
        } else if body.height >= 8 && body.width >= 40 {
            let [q, v] =
                Layout::vertical([Constraint::Percentage(50), Constraint::Fill(1)]).areas(body);
            queue_list(frame, q, app, theme);
            visualizers::render(frame.buffer_mut(), v, &app.vis, app.vis_mode, theme);
        } else if app.focus == Panel::Visualizer {
            visualizers::render(frame.buffer_mut(), body, &app.vis, app.vis_mode, theme);
        } else {
            queue_list(frame, body, app, theme);
        }
    }
    frame.render_widget(
        Paragraph::new(progress_line(app, theme, prog.width as usize)),
        prog,
    );
    frame.render_widget(
        Paragraph::new(hints_line(theme, hints.width as usize)),
        hints,
    );
}

fn draw_fullscreen(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let [vis, bar] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
    visualizers::render(frame.buffer_mut(), vis, &app.vis, app.vis_mode, theme);
    let title = track(app)
        .map(|t| {
            let a = t
                .artist
                .as_ref()
                .map(|a| format!(" — {a}"))
                .unwrap_or_default();
            format!("{}{a}", t.title)
        })
        .unwrap_or_else(|| "Nothing playing".into());
    let time = format!(
        "{} {} / {}",
        state_icon(app),
        fmt_dur(app.position),
        duration(app).map(fmt_dur).unwrap_or_else(|| "--:--".into())
    );
    let right = format!("{}  [F] exit  [V] mode ", app.vis_mode.label());
    let w = bar.width as usize;
    let room = w.saturating_sub(width(&time) + width(&right) + 4);
    let line = Line::from(vec![
        Span::styled(format!(" {time}  "), theme.fg(theme.accent)),
        Span::styled(fit(&title, room), theme.fg(theme.fg)),
    ]);
    frame.render_widget(Paragraph::new(line), bar);
    if width(&time) + width(&right) + 3 <= w {
        frame.render_widget(
            Paragraph::new(Line::styled(right, theme.fg(theme.dim)).right_aligned()),
            bar,
        );
    }
}

fn status_text(app: &App) -> Option<String> {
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
        .map(|(i, l)| {
            Line::styled(
                *l,
                theme
                    .fg(theme.grad(i as f32 / n as f32))
                    .add_modifier(Modifier::BOLD),
            )
        })
        .collect();
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::styled("Press ", theme.fg(theme.fg)),
        Span::styled("O", theme.fg(theme.accent).add_modifier(Modifier::BOLD)),
        Span::styled(" to open files", theme.fg(theme.fg)),
    ]));
    lines.push(Line::styled(
        fit(crate::TAGLINE, w),
        theme.fg(theme.accent2),
    ));
    lines.push(Line::styled(
        format!("by {}", crate::AUTHOR),
        theme.fg(theme.dim),
    ));
    let h = lines.len() as u16;
    let top = area.y + area.height.saturating_sub(h) / 2;
    let r = Rect {
        y: top,
        height: area.bottom().saturating_sub(top),
        ..area
    };
    frame.render_widget(Paragraph::new(lines).centered(), r);
}

fn queue_list(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let h = area.height as usize;
    let w = area.width as usize;
    let len = app.queue.items.len();
    if h == 0 || w == 0 || len == 0 {
        return;
    }
    let cursor = app.queue_cursor.min(len - 1);
    let off = cursor.saturating_sub(h - 1);
    let lines: Vec<Line> = app
        .queue
        .items
        .iter()
        .enumerate()
        .skip(off)
        .take(h)
        .map(|(i, t)| {
            let cur = app.queue.current == Some(i);
            let mark = if cur { "▶ " } else { "  " };
            let dur = t
                .duration
                .map(|d| format!(" {}", fmt_dur(d)))
                .unwrap_or_default();
            let text = match &t.artist {
                Some(a) => format!("{} — {a}", t.title),
                None => t.title.clone(),
            };
            let room = w.saturating_sub(2 + width(&dur));
            let text = fit(&text, room);
            let pad = room.saturating_sub(width(&text));
            let style = if i == cursor && app.focus == Panel::Queue {
                theme.highlight()
            } else if cur {
                theme.fg(theme.accent).add_modifier(Modifier::BOLD)
            } else if i == cursor {
                theme.fg(theme.fg).add_modifier(Modifier::UNDERLINED)
            } else {
                theme.fg(theme.fg)
            };
            let dstyle = if i == cursor && app.focus == Panel::Queue {
                style
            } else {
                theme.fg(theme.dim)
            };
            Line::from(vec![
                Span::raw(mark),
                Span::raw(text),
                Span::raw(" ".repeat(pad)),
                Span::styled(dur, dstyle),
            ])
            .style(style)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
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

/// Cover to draw, unless art is disabled in config.
fn cover(app: &App) -> Option<&artwork::Artwork> {
    app.artwork
        .as_deref()
        .filter(|_| app.config.artwork != ArtMode::Off)
}

fn now_playing(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    if area.is_empty() {
        return;
    }
    let art_w = width(VINYL[0]) as u16 + 2;
    let text_area = if let (Some(art), true) = (cover(app), area.width >= 30 && area.height >= 3) {
        // Square-ish box from the panel height: cells are ~2x taller than wide.
        let box_w = (area.height * 2).min(area.width / 2);
        artwork::render(
            frame,
            Rect {
                x: area.x + 1,
                width: box_w,
                ..area
            },
            art,
            app.config.artwork,
            theme,
        );
        Rect {
            x: area.x + box_w + 3,
            width: area.width - box_w - 3,
            ..area
        }
    } else if area.width >= 36 && area.height >= VINYL.len() as u16 {
        let art = Rect {
            width: art_w,
            ..area
        };
        let lines: Vec<Line> = VINYL
            .iter()
            .enumerate()
            .map(|(i, l)| Line::styled(format!(" {l}"), theme.fg(theme.grad(i as f32 / 5.0))))
            .collect();
        frame.render_widget(Paragraph::new(lines), art);
        Rect {
            x: area.x + art_w,
            width: area.width - art_w,
            ..area
        }
    } else {
        area
    };
    let w = text_area.width as usize;
    let t = track(app);
    let lines = match t {
        None => vec![
            Line::styled("Nothing playing", theme.fg(theme.dim)),
            Line::raw(""),
            Line::styled(fit("Press O to open files", w), theme.fg(theme.dim)),
        ],
        Some(t) => {
            let artist = t.artist.clone().unwrap_or_else(|| "Unknown artist".into());
            let album = t
                .album
                .as_ref()
                .map(|a| format!(" · {a}"))
                .unwrap_or_default();
            let year = t.year.map(|y| format!(" ({y})")).unwrap_or_default();
            let pos = app
                .queue
                .current
                .map(|i| format!("Track {} of {}", i + 1, app.queue.items.len()))
                .unwrap_or_default();
            vec![
                Line::styled(
                    fit(
                        &if app.now_playing_favorite {
                            format!("♥ {}", t.title)
                        } else {
                            t.title.clone()
                        },
                        w,
                    ),
                    theme.fg(theme.fg).add_modifier(Modifier::BOLD),
                ),
                Line::styled(
                    fit(&format!("{artist}{album}{year}"), w),
                    theme.fg(theme.accent2),
                ),
                Line::styled(fit(&tech_line(app, Some(t)), w), theme.fg(theme.dim)),
                Line::raw(""),
                Line::styled(
                    fit(&format!("{} {pos}", state_icon(app)), w),
                    theme.fg(theme.accent),
                ),
            ]
        }
    };
    frame.render_widget(Paragraph::new(lines), text_area);
}

/// `▶ 01:42 ━━━━━●───── 04:03   VOL 70%`
pub fn progress_line(app: &App, theme: &Theme, w: usize) -> Line<'static> {
    let dur = duration(app);
    let pos = fmt_dur(app.position);
    let end = dur.map(fmt_dur).unwrap_or_else(|| "--:--".into());
    let vol = volume_text(app);
    let icon = state_icon(app);
    let fixed = width(icon) + 1 + width(&pos) + 1 + 1 + width(&end) + 3 + width(&vol);
    let bw = w.saturating_sub(fixed);
    let mut spans = vec![
        Span::styled(format!("{icon} "), theme.fg(theme.accent)),
        Span::styled(pos, theme.fg(theme.fg)),
        Span::raw(" "),
    ];
    if bw >= 3 {
        let ratio = match dur {
            Some(d) if !d.is_zero() => {
                (app.position.as_secs_f64() / d.as_secs_f64()).clamp(0.0, 1.0)
            }
            _ => 0.0,
        };
        let knob = ((ratio * (bw - 1) as f64).round() as usize).min(bw - 1);
        spans.push(Span::styled("━".repeat(knob), theme.fg(theme.accent)));
        spans.push(Span::styled("●", theme.fg(theme.accent2)));
        spans.push(Span::styled("─".repeat(bw - 1 - knob), theme.fg(theme.dim)));
    }
    spans.push(Span::styled(format!(" {end}"), theme.fg(theme.fg)));
    spans.push(Span::raw("   "));
    spans.push(Span::styled(vol, theme.fg(theme.accent2)));
    Line::from(spans)
}

/// `[O] Open [SPACE] Play …`, keeping as many hints as fit.
pub fn hints_line(theme: &Theme, w: usize) -> Line<'static> {
    let mut spans = Vec::new();
    let mut used = 0;
    for (k, d) in HINTS {
        let n = k.len() + d.len() + 4;
        if used + n > w + 1 {
            break;
        }
        used += n;
        spans.push(Span::styled(
            format!("[{k}]"),
            theme.fg(theme.accent).add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(format!(" {d} "), theme.fg(theme.dim)));
    }
    Line::from(spans)
}
