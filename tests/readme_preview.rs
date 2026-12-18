//! Regenerates the README screenshots from the real renderer:
//! `COLORTERM=truecolor cargo test --test readme_preview -- --ignored`
use std::fmt::Write;
use std::path::PathBuf;
use std::time::Duration;

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::{Color, Modifier};
use roock::app::{App, Panel};
use roock::config::Config;
use roock::types::{PlayState, StreamInfo, TrackInfo, VisMode, VisualizerSnapshot};
use roock::ui::{self, theme::Theme};

const SONGS: [(&str, &str, &str, u64); 8] = [
    ("Neon Rain", "Lumen Drift", "City After Midnight", 243),
    (
        "Paper Satellites",
        "Lumen Drift",
        "City After Midnight",
        231,
    ),
    ("Slow Orbit", "Kaia Mori", "Low Tide", 318),
    ("Static Bloom", "Kaia Mori", "Low Tide", 276),
    ("Glass Harbor", "North Arcade", "Signals", 254),
    ("Afterglow Lines", "North Arcade", "Signals", 367),
    ("Quiet Machines", "Echo Field", "Analog Hearts", 299),
    ("Last Train Home", "Echo Field", "Analog Hearts", 412),
];

fn demo(theme: &str, t: f64) -> App {
    let mut app = App::new(Config {
        theme: theme.into(),
        ..Config::default()
    });
    app.audio_ok = true;
    app.queue.items = SONGS
        .iter()
        .map(|&(title, artist, album, secs)| TrackInfo {
            path: PathBuf::from(format!("/music/{title}.flac")),
            title: title.into(),
            artist: Some(artist.into()),
            album: Some(album.into()),
            duration: Some(Duration::from_secs(secs)),
            ..Default::default()
        })
        .collect();
    app.queue.current = Some(0);
    app.now_playing = app.queue.items.first().cloned();
    app.stream = Some(StreamInfo {
        codec: "flac".into(),
        sample_rate: 44100,
        channels: 2,
        bit_depth: Some(16),
        duration: Some(Duration::from_secs(243)),
    });
    app.position = Duration::from_secs(102);
    app.play_state = PlayState::Playing;
    let n = 64;
    let bands: Vec<f32> = (0..n)
        .map(|i| {
            let x = i as f32 / n as f32;
            (0.9 * (-x * 3.0).exp() + 0.25 * (x * 19.0 + t as f32).sin().abs()).min(1.0)
        })
        .collect();
    app.vis = VisualizerSnapshot {
        generation: 1,
        sample_rate: 44100,
        peaks: bands.iter().map(|b| (b + 0.08).min(1.0)).collect(),
        band_edges_hz: (0..=n)
            .map(|i| 20.0 * 1000f32.powf(i as f32 / n as f32))
            .collect(),
        bands_left: bands.clone(),
        bands_right: bands.clone(),
        wave_left: (0..1024).map(|i| (i as f32 / 20.0).sin() * 0.7).collect(),
        wave_right: (0..1024).map(|i| (i as f32 / 13.0).sin() * 0.6).collect(),
        waterfall: vec![bands.clone(); 64],
        bands,
        orbit_seconds: t,
        rms_left: 0.22,
        rms_right: 0.2,
        active: true,
    };
    app
}

fn hex(c: Color, default: Color) -> String {
    match c {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Reset => hex(default, Color::Black),
        // ponytail: themes are truecolor under COLORTERM=truecolor; named colors only as a fallback.
        Color::Black => "#000000".into(),
        Color::White | Color::Gray => "#d0d4d9".into(),
        _ => "#7d848c".into(),
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// One SVG: background rects per cell run, text per same-style run, each pinned to its cell width.
fn svg(app: &App, w: u16, h: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| ui::draw(f, app)).unwrap();
    let buf = term.backend().buffer().clone();
    let theme = Theme::by_name(&app.config.theme);
    let (cw, ch) = (8.4, 18.0);
    let (pad, bar) = (16.0, 28.0);
    let (vw, vh) = (cw * w as f64 + pad * 2.0, ch * h as f64 + pad * 2.0 + bar);
    let bg = hex(theme.bg, Color::Black);
    let mut s = String::new();
    write!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{vw}" height="{vh}" viewBox="0 0 {vw} {vh}" font-family="SFMono-Regular,Menlo,Consolas,'DejaVu Sans Mono',monospace" font-size="14">"#
    )
    .unwrap();
    write!(
        s,
        r##"<rect width="{vw}" height="{vh}" rx="10" fill="{bg}"/><rect width="{vw}" height="{bar}" rx="10" fill="#ffffff10"/><circle cx="18" cy="14" r="5" fill="#ff5f57"/><circle cx="36" cy="14" r="5" fill="#febc2e"/><circle cx="54" cy="14" r="5" fill="#28c840"/>"##
    )
    .unwrap();
    for y in 0..h {
        let top = bar + pad + ch * y as f64;
        let mut x = 0;
        while x < w {
            let cell = &buf[(x, y)];
            let (fg, cbg, bold) = (
                hex(cell.fg, theme.fg),
                hex(cell.bg, theme.bg),
                cell.modifier.contains(Modifier::BOLD),
            );
            let start = x;
            let mut text = String::new();
            while x < w {
                let c = &buf[(x, y)];
                if hex(c.fg, theme.fg) != fg
                    || hex(c.bg, theme.bg) != cbg
                    || c.modifier.contains(Modifier::BOLD) != bold
                {
                    break;
                }
                text.push_str(c.symbol());
                x += 1;
            }
            let left = pad + cw * start as f64;
            let len = cw * (x - start) as f64;
            if cbg != bg {
                write!(
                    s,
                    r#"<rect x="{left}" y="{top}" width="{len}" height="{ch}" fill="{cbg}"/>"#
                )
                .unwrap();
            }
            if !text.trim().is_empty() {
                let weight = if bold { r#" font-weight="bold""# } else { "" };
                write!(
                    s,
                    r#"<text x="{left}" y="{}" fill="{fg}"{weight} textLength="{len}" lengthAdjust="spacingAndGlyphs" xml:space="preserve">{}</text>"#,
                    top + ch * 0.75,
                    esc(&text)
                )
                .unwrap();
            }
        }
    }
    s.push_str("</svg>\n");
    s
}

#[test]
#[ignore = "writes docs/preview/*.svg"]
fn readme_previews() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/preview");
    std::fs::create_dir_all(&dir).unwrap();
    let mut library = demo("aura", 4.0);
    library.focus = Panel::Library;
    let mut spectrum = demo("catppuccin-mocha", 6.0);
    spectrum.focus = Panel::Visualizer;
    spectrum.vis_mode = VisMode::Spectrum;
    let mut full = demo("gruvbox", 9.0);
    full.fullscreen = true;
    let shots = [
        ("orbit", demo("aura", 2.6), 110, 32),
        ("library", library, 110, 32),
        ("spectrum", spectrum, 110, 32),
        ("fullscreen", full, 110, 32),
        ("compact", demo("nord", 5.0), 50, 15),
    ];
    for (name, app, w, h) in shots {
        let out = svg(&app, w, h);
        assert!(out.contains("<text"), "{name} rendered nothing");
        std::fs::write(dir.join(format!("{name}.svg")), out).unwrap();
    }
}
