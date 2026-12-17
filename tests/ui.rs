//! TUI render, file browser and keybinding integration tests (T04).

use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use roock::app::{App, Panel};
use roock::config::Config;
use roock::types::{PlayState, StreamInfo, TrackInfo, VisMode, VisualizerSnapshot};
use roock::ui::file_browser::{BrowserOutcome, FileBrowser};
use roock::ui::{self, theme::Theme};

const SIZES: [(u16, u16); 9] = [
    (0, 0),
    (1, 1),
    (10, 3),
    (19, 5),
    (40, 12),
    (79, 19),
    (80, 24),
    (120, 40),
    (250, 80),
];

fn render(app: &App, w: u16, h: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| ui::draw(f, app)).unwrap();
    let buf = term.backend().buffer().clone();
    let mut out = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

fn populated() -> App {
    let mut app = App::new(Config::default());
    app.audio_ok = true;
    app.queue.items = (0..30)
        .map(|i| TrackInfo {
            path: PathBuf::from(format!("/music/track {i}.flac")),
            title: format!("Track {i} — ünïcödé 曲名 with a very long title that must be cut"),
            artist: Some("deroock".into()),
            album: Some("Console Kit".into()),
            duration: Some(Duration::from_secs(243)),
            ..Default::default()
        })
        .collect();
    app.queue.current = Some(3);
    app.queue_cursor = 25;
    app.now_playing = app.queue.items.get(3).cloned();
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
    let bands: Vec<f32> = (0..n).map(|i| ((i as f32) * 0.3).sin().abs()).collect();
    app.vis = VisualizerSnapshot {
        generation: 1,
        sample_rate: 44100,
        peaks: bands.iter().map(|b| (b + 0.05).min(1.0)).collect(),
        band_edges_hz: (0..=n)
            .map(|i| 20.0 * 1000f32.powf(i as f32 / n as f32))
            .collect(),
        bands_left: bands.clone(),
        bands_right: bands.clone(),
        wave_left: (0..1024).map(|i| (i as f32 / 20.0).sin()).collect(),
        wave_right: (0..1024).map(|i| (i as f32 / 13.0).sin()).collect(),
        waterfall: vec![bands.clone(); 64],
        bands,
        active: true,
        ..Default::default()
    };
    app.status = Some("Added 30 tracks".into());
    app.scanning = Some((120, 30));
    app
}

#[test]
fn renders_every_size_without_panic() {
    let empty = App::new(Config::default());
    let full = populated();
    for (w, h) in SIZES {
        render(&empty, w, h);
        render(&full, w, h);
    }
}

#[test]
fn every_mode_theme_and_overlay_renders() {
    let mut app = populated();
    for theme in roock::config::THEMES {
        app.config.theme = theme.to_string();
        for mode in VisMode::ALL {
            app.vis_mode = mode;
            for fs in [false, true] {
                app.fullscreen = fs;
                for (w, h) in SIZES {
                    render(&app, w, h);
                }
            }
        }
    }
    app.show_help = true;
    app.browser = Some(FileBrowser::new(PathBuf::from("."), false));
    app.config.muted = true;
    app.audio_ok = false;
    for (w, h) in SIZES {
        render(&app, w, h);
    }
}

#[test]
fn main_view_text_80x24() {
    let t = render(&App::new(Config::default()), 80, 24);
    assert!(t.contains("R O O C K"), "{t}");
    assert!(t.contains("QUEUE"));
    assert!(t.contains("Press O to open files"));
    assert!(t.contains("by deroock"));
    assert!(t.contains("[O] Open [SPACE] Play [V] Visualizer [/] Search [?] Help [Q] Quit"));
    assert!(t.contains("SPECTRUM"));

    let mut app = populated();
    app.focus = Panel::Queue;
    let t = render(&app, 80, 24);
    assert!(t.contains("QUEUE · 30"), "{t}");
    assert!(t.contains("NOW PLAYING"));
    assert!(t.contains("01:42") && t.contains("04:03") && t.contains("VOL 70%"));
    assert!(t.contains("FLAC · 44.1 kHz"));
    assert!(t.contains("Scanning"));
    assert!(
        t.contains("Track 25"),
        "cursor row must be scrolled into view:\n{t}"
    );
    assert!(t.contains('▶') && t.contains('●'));
    assert!(t.contains("20Hz"));

    app.config.muted = true;
    app.audio_ok = false;
    let t = render(&app, 120, 30);
    assert!(t.contains("MUTE") && t.contains("NO AUDIO"));
    assert!(t.contains(roock::TAGLINE));
}

#[test]
fn fullscreen_help_browser_and_small() {
    let mut app = populated();
    app.fullscreen = true;
    let t = render(&app, 80, 24);
    assert!(t.contains("SPECTRUM") && t.contains("[F] exit"), "{t}");
    assert!(!t.contains("QUEUE"));

    let mut app = App::new(Config::default());
    app.show_help = true;
    let t = render(&app, 120, 40);
    assert!(
        t.contains("HELP") && t.contains("Ctrl+C") && t.contains("Cycle visualizer"),
        "{t}"
    );

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("song one.mp3"), b"x").unwrap();
    let mut app = App::new(Config::default());
    app.browser = Some(FileBrowser::new(dir.path().to_path_buf(), false));
    let t = render(&app, 80, 24);
    assert!(
        t.contains("OPEN") && t.contains("song one.mp3") && t.contains("0 selected"),
        "{t}"
    );

    let t = render(&App::new(Config::default()), 15, 4);
    assert!(t.contains("small"), "{t}");
}

#[test]
fn compact_layout() {
    let t = render(&populated(), 60, 15);
    assert!(t.contains("R O O C K") && t.contains("04:03"), "{t}");
    assert!(Theme::by_name("monochrome").name == "monochrome");
}

// ---------- file browser ----------

fn key(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}

fn ch(c: char) -> KeyEvent {
    key(KeyCode::Char(c))
}

fn names(b: &FileBrowser) -> Vec<String> {
    b.visible().iter().map(|e| e.name.clone()).collect()
}

fn tree() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    std::fs::create_dir(p.join("Zeta dir")).unwrap();
    std::fs::create_dir(p.join("alpha")).unwrap();
    std::fs::create_dir(p.join(".hidden_dir")).unwrap();
    std::fs::write(p.join("b song.MP3"), b"123").unwrap();
    std::fs::write(p.join("Ärger ü 曲.flac"), b"12345").unwrap();
    std::fs::write(p.join("a.wav"), b"1").unwrap();
    std::fs::write(p.join("notes.txt"), b"no").unwrap();
    std::fs::write(p.join(".secret.mp3"), b"no").unwrap();
    std::fs::write(p.join("alpha").join("inner.ogg"), b"x").unwrap();
    d
}

#[test]
fn browser_listing_sorting_hidden() {
    let d = tree();
    let mut b = FileBrowser::new(d.path().to_path_buf(), false);
    assert_eq!(b.error, None);
    assert_eq!(
        names(&b),
        [
            "..",
            "alpha",
            "Zeta dir",
            "a.wav",
            "b song.MP3",
            "Ärger ü 曲.flac"
        ]
    );
    let f = b
        .entries
        .iter()
        .find(|e| e.name == "Ärger ü 曲.flac")
        .unwrap();
    assert_eq!(f.size, Some(5));
    assert!(b.entries.iter().all(|e| e.is_dir == e.size.is_none()));
    b.handle_key(&ch('.'));
    assert!(names(&b).contains(&".hidden_dir".to_string()));
    assert!(names(&b).contains(&".secret.mp3".to_string()));
    b.handle_key(&ch('.'));
    assert!(!names(&b).contains(&".secret.mp3".to_string()));
}

#[test]
fn browser_navigation() {
    let d = tree();
    let root = d.path().to_path_buf();
    let mut b = FileBrowser::new(root.clone(), false);
    b.handle_key(&ch('j')); // alpha
    assert_eq!(b.current().unwrap().name, "alpha");
    b.handle_key(&key(KeyCode::Enter));
    assert_eq!(b.cwd, root.join("alpha"));
    assert_eq!(names(&b), ["..", "inner.ogg"]);
    b.handle_key(&key(KeyCode::Backspace));
    assert_eq!(b.cwd, root);
    assert_eq!(
        b.current().unwrap().name,
        "alpha",
        "cursor returns to the dir we left"
    );
    b.handle_key(&key(KeyCode::End));
    assert_eq!(b.current().unwrap().name, "Ärger ü 曲.flac");
    b.handle_key(&key(KeyCode::Home));
    assert_eq!(b.cursor, 0);
    b.handle_key(&key(KeyCode::Up));
    assert_eq!(b.cursor, 0);
    b.handle_key(&key(KeyCode::PageDown));
    assert_eq!(b.cursor, names(&b).len() - 1);
    // Enter on '..' goes up.
    b.handle_key(&ch('g'));
    b.handle_key(&key(KeyCode::Enter));
    assert_eq!(b.cwd, root.parent().unwrap());
    assert_eq!(b.handle_key(&key(KeyCode::Esc)), BrowserOutcome::Close);
    assert_eq!(b.handle_key(&ch('q')), BrowserOutcome::Close);
}

#[test]
fn browser_select_enqueue_replace() {
    let d = tree();
    let root = d.path().to_path_buf();
    let mut b = FileBrowser::new(root.clone(), false);
    // '..' can't be selected.
    b.handle_key(&ch(' '));
    assert!(b.selected.is_empty());
    b.handle_key(&key(KeyCode::Down)); // alpha
    b.handle_key(&ch(' ')); // select alpha, cursor → Zeta dir
    b.handle_key(&ch('j')); // a.wav
    b.handle_key(&ch(' ')); // select a.wav
    assert_eq!(b.selected.len(), 2);
    match b.handle_key(&ch('a')) {
        BrowserOutcome::Enqueue(v) => {
            assert_eq!(v, vec![root.join("a.wav"), root.join("alpha")]);
        }
        o => panic!("{o:?}"),
    }
    assert!(b.selected.is_empty());
    // Enqueue with no selection = cursor entry.
    b.handle_key(&ch('G'));
    let last = b.current().unwrap().path.clone();
    assert_eq!(
        b.handle_key(&ch('a')),
        BrowserOutcome::Enqueue(vec![last.clone()])
    );
    // Enter on file = replace/play.
    assert_eq!(
        b.handle_key(&key(KeyCode::Enter)),
        BrowserOutcome::Replace(vec![last])
    );
    // Select all files, toggle back off.
    b.handle_key(&ch('A'));
    assert_eq!(b.selected.len(), 3);
    b.handle_key(&KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    assert!(b.selected.is_empty());
}

#[test]
fn browser_filter() {
    let d = tree();
    let mut b = FileBrowser::new(d.path().to_path_buf(), false);
    b.handle_key(&ch('/'));
    assert!(b.filtering);
    for c in "ÄRG".chars() {
        b.handle_key(&ch(c));
    }
    assert_eq!(names(&b), ["..", "Ärger ü 曲.flac"]);
    // 'q' while filtering types, doesn't close.
    assert_eq!(b.handle_key(&ch('q')), BrowserOutcome::None);
    assert_eq!(names(&b), [".."]);
    b.handle_key(&key(KeyCode::Backspace));
    b.handle_key(&key(KeyCode::Enter));
    assert!(!b.filtering);
    assert_eq!(b.filter, "ÄRG");
    b.handle_key(&ch('/'));
    b.handle_key(&key(KeyCode::Esc));
    assert!(b.filter.is_empty() && !b.filtering);
    assert_eq!(names(&b).len(), 6);
}

#[test]
fn browser_errors() {
    let missing = std::env::temp_dir().join("roock-definitely-missing-dir/sub");
    let b = FileBrowser::new(missing, false);
    assert!(b.error.is_some());

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let d = tree();
        let locked = d.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        // Skip the assertion when running as root (permissions not enforced).
        let enforced = std::fs::read_dir(&locked).is_err();
        let mut b = FileBrowser::new(d.path().to_path_buf(), false);
        let before = names(&b);
        let i = before.iter().position(|n| n == "locked").unwrap();
        b.cursor = i;
        b.handle_key(&key(KeyCode::Enter));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        if enforced {
            assert!(b.error.is_some());
            assert_eq!(b.cwd, d.path());
            assert_eq!(names(&b), before);
        }
    }
}

#[cfg(unix)]
#[test]
fn browser_symlinks() {
    let d = tree();
    let p = d.path();
    std::os::unix::fs::symlink(p.join("alpha"), p.join("link dir")).unwrap();
    std::os::unix::fs::symlink(p.join("gone.mp3"), p.join("broken.mp3")).unwrap();
    std::os::unix::fs::symlink(p, p.join("alpha").join("loop")).unwrap();
    let b = FileBrowser::new(p.to_path_buf(), false);
    let link = b.entries.iter().find(|e| e.name == "link dir").unwrap();
    assert!(link.is_dir);
    let broken = b.entries.iter().find(|e| e.name == "broken.mp3").unwrap();
    assert_eq!(broken.size, Some(0));
}

#[test]
fn browser_large_dir() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..3000 {
        std::fs::write(d.path().join(format!("t{i:05}.mp3")), b"").unwrap();
    }
    let t = std::time::Instant::now();
    let mut b = FileBrowser::new(d.path().to_path_buf(), false);
    assert_eq!(b.entries.len(), 3001);
    for _ in 0..50 {
        b.handle_key(&key(KeyCode::PageDown));
    }
    let mut app = App::new(Config::default());
    app.browser = Some(b);
    render(&app, 120, 40);
    assert!(t.elapsed() < Duration::from_secs(5));
}

// ---------- keybindings ----------

#[test]
fn keybindings() {
    use roock::input::Action;
    use roock::input::keybindings::map_key;
    let m = |c, md| map_key(&KeyEvent::new(c, md));
    assert_eq!(
        m(KeyCode::Char('c'), KeyModifiers::CONTROL),
        Some(Action::Quit)
    );
    assert_eq!(
        m(KeyCode::Char('O'), KeyModifiers::SHIFT),
        Some(Action::OpenBrowser)
    );
    assert_eq!(
        m(KeyCode::Char('V'), KeyModifiers::SHIFT),
        Some(Action::CycleVisualizer)
    );
    assert_eq!(
        m(KeyCode::Char('J'), KeyModifiers::SHIFT),
        Some(Action::MoveDown)
    );
    assert_eq!(
        m(KeyCode::Right, KeyModifiers::SHIFT),
        Some(Action::SeekBy(30))
    );
    let mut rel = KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE);
    rel.kind = crossterm::event::KeyEventKind::Release;
    assert_eq!(map_key(&rel), None);
}

// ---------- artwork ----------

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;
use roock::types::ArtMode;
use roock::ui::artwork::{self, Artwork};
use roock::ui::theme::ColorDepth;
use std::sync::Arc;

const ART_MODES: [ArtMode; 6] = [
    ArtMode::HalfBlock,
    ArtMode::Ascii,
    ArtMode::Braille,
    ArtMode::Blocks,
    ArtMode::Mono,
    ArtMode::Off,
];

fn cover() -> Artwork {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/cover.png"
    ))
    .unwrap();
    Artwork::from_bytes(&bytes).expect("fixture decodes")
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn art_buf(art: &Artwork, mode: ArtMode, w: u16, h: u16, theme: &Theme) -> Buffer {
    let area = Rect::new(0, 0, w, h);
    let mut buf = Buffer::empty(area);
    artwork::render_buf(&mut buf, area, art, mode, theme);
    buf
}

/// Bounding box (cols, rows) of cells the renderer touched (non-blank symbol or bg set).
fn drawn_box(buf: &Buffer) -> (u16, u16) {
    let a = buf.area;
    let cells: Vec<(u16, u16)> = (0..a.height)
        .flat_map(|y| (0..a.width).map(move |x| (x, y)))
        .filter(|&(x, y)| buf[(x, y)].symbol() != " " || buf[(x, y)].bg != Color::Reset)
        .collect();
    if cells.is_empty() {
        return (0, 0);
    }
    let span = |f: fn(&(u16, u16)) -> u16| {
        cells.iter().map(f).max().unwrap() - cells.iter().map(f).min().unwrap() + 1
    };
    (span(|c| c.0), span(|c| c.1))
}

#[test]
fn artwork_decode() {
    let a = cover();
    assert_eq!((a.width, a.height), (64, 64));
    assert_eq!(a.rgb.len(), 64 * 64 * 3);
    assert_eq!(Artwork::from_bytes(b"definitely not an image"), None);
    assert_eq!(Artwork::from_bytes(&[]), None);
    let mut truncated = png(32, 32);
    truncated.truncate(truncated.len() / 2);
    assert_eq!(Artwork::from_bytes(&truncated), None);
    let big = Artwork::from_bytes(&png(1000, 500)).unwrap();
    assert_eq!((big.width, big.height), (160, 80));
    assert_eq!(big.rgb.len(), 160 * 80 * 3);
    // Oversized side is rejected before full decode (decompression-bomb guard).
    assert_eq!(Artwork::from_bytes(&png(9000, 1)), None);
}

#[test]
fn artwork_render_every_mode_and_size() {
    let a = cover();
    let broken = Artwork {
        width: 10,
        height: 10,
        rgb: vec![],
    };
    for depth in [
        ColorDepth::TrueColor,
        ColorDepth::Ansi256,
        ColorDepth::Ansi16,
        ColorDepth::Mono,
    ] {
        let theme = Theme::by_name("nord").adapt(depth);
        for mode in ART_MODES {
            for (w, h) in [(0, 0), (1, 1), (10, 5), (40, 20), (120, 40)] {
                let buf = art_buf(&a, mode, w, h, &theme);
                art_buf(&broken, mode, w, h, &theme);
                if mode == ArtMode::Off {
                    assert_eq!(drawn_box(&buf), (0, 0));
                }
                // Depth respected: nothing richer than the terminal can show.
                for c in buf.content() {
                    for col in [c.fg, c.bg] {
                        match depth {
                            ColorDepth::Ansi256 => assert!(!matches!(col, Color::Rgb(..))),
                            ColorDepth::Ansi16 | ColorDepth::Mono => {
                                assert!(!matches!(col, Color::Rgb(..) | Color::Indexed(_)))
                            }
                            ColorDepth::TrueColor => {}
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn artwork_halfblock_colors_and_aspect() {
    let a = cover();
    let theme = Theme::by_name("cyberpunk");
    let buf = art_buf(&a, ArtMode::HalfBlock, 40, 20, &theme);
    assert!(buf.content().iter().any(|c| c.symbol() == "▀"
        && matches!(c.fg, Color::Rgb(..))
        && matches!(c.bg, Color::Rgb(..))));
    // Square image: cells are 1:2, so twice as many columns as rows.
    assert_eq!(drawn_box(&buf), (40, 20));
    // Wide area: limited by height, centered.
    let buf = art_buf(&a, ArtMode::HalfBlock, 100, 10, &theme);
    assert_eq!(drawn_box(&buf), (20, 10));
    assert_eq!(buf[(40, 0)].symbol(), "▀");
    assert_eq!(buf[(39, 0)].symbol(), " ");
    // 2:1 image in a square-ish area keeps its shape too.
    let wide = Artwork::from_bytes(&png(1000, 500)).unwrap();
    let buf = art_buf(&wide, ArtMode::Blocks, 40, 40, &theme);
    assert_eq!(drawn_box(&buf), (40, 10));
    // Mono depth falls back to an uncolored ASCII ramp.
    let buf = art_buf(
        &a,
        ArtMode::HalfBlock,
        40,
        20,
        &theme.adapt(ColorDepth::Mono),
    );
    assert!(buf.content().iter().all(|c| c.symbol() != "▀"));
    assert!(
        buf.content()
            .iter()
            .any(|c| "@%#*+=-:.".contains(c.symbol()))
    );
    // Braille produces dot patterns.
    let buf = art_buf(&a, ArtMode::Braille, 40, 20, &theme);
    assert!(buf.content().iter().any(|c| {
        c.symbol()
            .chars()
            .all(|ch| ('\u{2801}'..='\u{28FF}').contains(&ch))
    }));
}

#[test]
fn app_with_artwork_renders() {
    let mut app = populated();
    app.artwork = Some(Arc::new(cover()));
    for theme in roock::config::THEMES {
        app.config.theme = theme.to_string();
        for mode in ART_MODES {
            app.config.artwork = mode;
            for (w, h) in [(80, 24), (120, 40)] {
                let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
                term.draw(|f| ui::draw_with_theme(f, &app, &Theme::by_name(theme)))
                    .unwrap();
                let buf = term.backend().buffer();
                // Vinyl placeholder has a few '▀' too; a half-block cover has dozens.
                let halves = buf.content().iter().filter(|c| c.symbol() == "▀").count();
                assert_eq!(
                    halves > 20,
                    mode == ArtMode::HalfBlock,
                    "{theme} {mode:?} {w}x{h}"
                );
                let t = render(&app, w, h);
                assert!(t.contains("NOW PLAYING") && t.contains("Track 3"), "{t}");
            }
        }
    }
    // Off keeps the vinyl placeholder.
    app.config.artwork = ArtMode::Off;
    assert!(render(&app, 80, 24).contains('●'));
}

#[test]
fn every_vis_mode_empty_and_populated() {
    let empty_vis = App::new(Config::default()).vis;
    let mut app = populated();
    for vis in [empty_vis, app.vis.clone()] {
        app.vis = vis;
        for mode in VisMode::ALL {
            app.vis_mode = mode;
            for fs in [false, true] {
                app.fullscreen = fs;
                for (w, h) in [(20, 5), (40, 12), (80, 24), (120, 40), (250, 80)] {
                    let t = render(&app, w, h);
                    if fs {
                        assert!(t.contains("[F] exit") || w < 60, "{mode:?} {w}x{h}\n{t}");
                        assert!(!t.contains("QUEUE"));
                    }
                }
            }
        }
    }
}
/// Visual check: `cargo test --test ui dump -- --ignored --nocapture`.
#[test]
#[ignore]
fn dump() {
    let mut app = populated();
    println!("{}", render(&App::new(Config::default()), 80, 24));
    println!("{}", render(&app, 100, 30));
    app.artwork = Some(Arc::new(cover()));
    for mode in [ArtMode::Ascii, ArtMode::Braille] {
        app.config.artwork = mode;
        println!("{}", render(&app, 120, 40));
    }
    app.vis_mode = VisMode::Waveform;
    println!("{}", render(&app, 60, 15));
    app.vis_mode = VisMode::Circular;
    app.fullscreen = true;
    println!("{}", render(&app, 80, 24));
    app.fullscreen = false;
    app.show_help = true;
    println!("{}", render(&app, 120, 40));
    app.show_help = false;
    app.browser = Some(FileBrowser::new(PathBuf::from("tests/fixtures"), false));
    println!("{}", render(&app, 80, 24));
}
