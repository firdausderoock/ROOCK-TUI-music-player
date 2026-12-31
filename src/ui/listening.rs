use super::{
    App, Frame, PlayState, Rect, RepeatMode, Theme, fit, put, status_row, status_text, track,
    transport, visualizers, width,
};

/// Minimum 40×12. A tall, narrow terminal stacks Orbit above the song (study 01).
pub(super) fn draw(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let buf = frame.buffer_mut();
    let compact = area.width < 70;
    let short = area.height < 20;
    let pad = if compact { 2 } else { 4 };
    let x = area.x + pad;
    let right = area.right() - pad;
    let w = right - x;
    let top = area.y + if short { 0 } else { 2 };
    let bar = area.bottom() - if short { 3 } else { 5 };
    let index = app.queue.current.unwrap_or(app.queue_cursor);
    let len = app.queue.items.len();
    let accent = theme.fg(theme.accent);
    let muted = theme.muted();
    let fg = theme.fg(theme.fg);
    put(buf, x, top, "R O O C K", 9, theme.bold(theme.accent));
    let kit = "Rust Offline Orchestrated Console Kit";
    put(
        buf,
        x,
        top + 1,
        &fit(kit, usize::from(w)),
        usize::from(w),
        muted,
    );
    let mut state = match app.play_state {
        PlayState::Playing => "▶ Playing",
        PlayState::Paused => "Ⅱ Paused",
        PlayState::Stopped => "■ Stopped",
    }
    .to_owned();
    if !app.audio_ok {
        state = "NO AUDIO".into();
    }
    if index < len {
        state.push_str(&format!("   {} / {len}", index + 1));
    }
    let state = fit(&state, (w - 10) as usize);
    put(
        buf,
        right - width(&state) as u16,
        top,
        &state,
        w as usize,
        if app.audio_ok {
            accent
        } else {
            theme.bold(theme.warning)
        },
    );
    if !compact {
        let repeat = match app.queue.repeat {
            RepeatMode::Off => "",
            RepeatMode::All => "↻ ALL",
            RepeatMode::One => "↻ ONE",
        };
        let shuffle = if app.queue.shuffle { "⇄ SHUF  " } else { "" };
        put(
            buf,
            x + 12,
            top,
            &format!("{shuffle}{repeat}"),
            usize::from(w - 13).saturating_sub(width(&state)),
            muted,
        );
    }
    let body_y = top + 2;
    let body_h = bar - body_y - 1;
    let (meta, vis) = if compact && body_h >= 16 {
        (
            Rect::new(x + 1, bar - 9, w - 2, 8),
            Rect::new(x, body_y, w, body_h - 8),
        )
    } else {
        let split = x + w / 2;
        (
            Rect::new(x + 1, body_y, w / 2 - 2, body_h),
            Rect::new(split, body_y, right - split, body_h),
        )
    };
    visualizers::render(buf, vis, &app.vis, app.vis_mode, theme, !compact);
    let room = meta.width as usize;
    let spacious = !compact && meta.height >= 10;
    let y = meta.y + meta.height.saturating_sub(if spacious { 10 } else { 7 }) / 3;
    let mut line = |offset, s: &str, style| {
        put(buf, meta.x, y + offset, &fit(s, room), room, style);
    };
    if let Some(t) = track(app) {
        let heart = if app.now_playing_favorite { "♥ " } else { "" };
        line(0, &format!("{heart}{}", t.title), theme.bold(theme.fg));
        line(1, t.artist.as_deref().unwrap_or("Unknown artist"), accent);
        line(
            if spacious { 3 } else { 2 },
            t.album.as_deref().unwrap_or_default(),
            muted,
        );
        if spacious {
            let (codec, rate) = match &app.stream {
                Some(s) => (Some(s.codec.as_str()), Some(s.sample_rate)),
                None => (t.codec.as_deref(), t.sample_rate),
            };
            let mut tech = codec.unwrap_or_default().to_uppercase();
            if let Some(rate) = rate.filter(|r| *r > 0) {
                if !tech.is_empty() {
                    tech.push_str("  /  ");
                }
                tech.push_str(&format!("{} kHz", rate as f64 / 1000.));
            }
            line(4, &tech, muted);
        }
        let next = if spacious {
            7
        } else if meta.height >= 7 {
            4
        } else {
            3
        };
        for (i, t) in app.queue.upcoming(index).enumerate() {
            if i == 0 {
                line(next, "UP NEXT", muted);
            }
            let text = match &t.artist {
                Some(a) => format!("{}  /  {a}", t.title),
                None => t.title.clone(),
            };
            line(next + 1 + i as u16, &text, fg);
        }
    } else {
        line(0, "Press O to open files", theme.bold(theme.fg));
        line(2, crate::TAGLINE, muted);
        line(3, &format!("by {}", crate::AUTHOR), muted);
    }
    transport(buf, x, bar, w, app, theme, false);
    let volume = if app.config.muted {
        "MUTE".into()
    } else {
        format!("Vol {}%", app.config.volume)
    };
    // (text, priority): lowest priority drops first until the row fits beside the volume.
    let (hints, gap): (&[(&str, u8)], &str) = if compact {
        (
            &[
                ("Space Play", 0),
                ("N Next", 3),
                ("Shift+Tab Queue", 1),
                ("? Help", 2),
            ],
            "   ",
        )
    } else {
        (
            &[
                ("Space Play / Pause", 0),
                ("N Next", 2),
                ("Shift+Tab Queue", 1),
                ("Tab Library", 3),
                ("T Theme", 4),
            ],
            "    ",
        )
    };
    let limit = (w as usize).saturating_sub(volume.len() + 1);
    let mut keep = hints.len() as u8;
    let hints = loop {
        let row: Vec<&str> = hints
            .iter()
            .filter(|(_, p)| *p < keep)
            .map(|(s, _)| *s)
            .collect();
        let row = row.join(gap);
        if width(&row) <= limit || keep <= 1 {
            break row;
        }
        keep -= 1;
    };
    put(buf, x, bar + 2, &fit(&hints, limit), limit, muted);
    put(
        buf,
        right - volume.len() as u16,
        bar + 2,
        &volume,
        volume.len(),
        if app.config.muted {
            theme.bold(theme.warning)
        } else {
            fg
        },
    );
    if let Some(s) = status_text(app) {
        status_row(buf, x, bar + 1, w, &s, theme);
    }
}
