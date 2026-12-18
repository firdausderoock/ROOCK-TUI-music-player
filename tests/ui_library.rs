//! Library panel: navigation, search, playlists, M3U, render (T12).

use std::path::{Path, PathBuf};
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use roock::app::{App, Panel};
use roock::config::Config;
use roock::library::database::Library;
use roock::library::playlist;
use roock::types::TrackInfo;
use roock::ui::library::{self, Level, LibOutcome, LibraryBrowser, LibraryView};
use roock::ui::{self, theme::Theme};

fn t(path: &str, title: &str, artist: &str, album: &str, genre: &str, no: u32) -> TrackInfo {
    TrackInfo {
        path: PathBuf::from(path),
        title: title.into(),
        artist: Some(artist.into()),
        album: Some(album.into()),
        genre: Some(genre.into()),
        track_no: Some(no),
        duration: Some(Duration::from_secs(100 + no as u64)),
        ..Default::default()
    }
}

fn db() -> Library {
    let mut db = Library::open_in_memory().unwrap();
    db.upsert_tracks(&[
        t(
            "/music/fx/02 beta.flac",
            "Beta",
            "deroock",
            "ROOCK Fixtures",
            "Synthwave",
            2,
        ),
        t(
            "/music/fx/01 alpha.flac",
            "Alpha",
            "deroock",
            "ROOCK Fixtures",
            "Synthwave",
            1,
        ),
        t(
            "/music/other/ça.mp3",
            "Ça va 曲名",
            "Zoë",
            "Ünïcode",
            "Ambient",
            1,
        ),
        TrackInfo::from_path("/music/loose.wav"),
    ])
    .unwrap();
    db
}

fn key(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}

fn ch(c: char) -> KeyEvent {
    let m = if c.is_uppercase() {
        KeyModifiers::SHIFT
    } else {
        KeyModifiers::NONE
    };
    KeyEvent::new(KeyCode::Char(c), m)
}

fn press(lib: &mut LibraryBrowser, db: &mut Library, k: KeyEvent) -> LibOutcome {
    lib.handle_key(&k, db, &[])
}

fn typ(lib: &mut LibraryBrowser, db: &mut Library, s: &str) {
    for c in s.chars() {
        assert_eq!(press(lib, db, ch(c)), LibOutcome::None, "typing {c:?}");
    }
}

fn clear(lib: &mut LibraryBrowser, db: &mut Library) {
    for _ in 0..400 {
        press(lib, db, key(KeyCode::Backspace));
    }
}

/// Fresh browser, top level, cursor moved to `view`, opened.
fn open(view: LibraryView, db: &mut Library) -> LibraryBrowser {
    let mut lib = LibraryBrowser::default();
    lib.refresh(db);
    while lib.view != view {
        assert_eq!(press(&mut lib, db, key(KeyCode::Down)), LibOutcome::None);
    }
    assert_eq!(press(&mut lib, db, key(KeyCode::Enter)), LibOutcome::None);
    lib
}

fn titles(o: &LibOutcome) -> Vec<String> {
    match o {
        LibOutcome::Play { tracks, .. } | LibOutcome::Enqueue(tracks) => {
            tracks.iter().map(|t| t.title.clone()).collect()
        }
        o => panic!("not a track outcome: {o:?}"),
    }
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn render_lib(lib: &LibraryBrowser, w: u16, h: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| library::render(f, f.area(), lib, &Theme::by_name("cyberpunk"), true))
        .unwrap();
    dump(&term)
}

fn dump(term: &Terminal<TestBackend>) -> String {
    let buf = term.backend().buffer();
    let mut out = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

#[test]
fn albums_drill_down_and_play() {
    let mut db = db();
    let mut lib = open(LibraryView::Albums, &mut db);
    assert_eq!(lib.level(), Level::Groups);
    assert_eq!(lib.breadcrumb(), "LIBRARY › Albums");
    // Albums sorted: "ROOCK Fixtures", "Ünïcode".
    assert_eq!(
        press(&mut lib, &mut db, key(KeyCode::Enter)),
        LibOutcome::None
    );
    assert_eq!(lib.breadcrumb(), "LIBRARY › Albums › ROOCK Fixtures");
    press(&mut lib, &mut db, ch('j'));
    let o = press(&mut lib, &mut db, key(KeyCode::Enter));
    assert_eq!(titles(&o), ["Alpha", "Beta"]);
    assert!(matches!(o, LibOutcome::Play { start: 1, .. }));
    assert_eq!(titles(&press(&mut lib, &mut db, ch('a'))), ["Beta"]);
    assert_eq!(
        titles(&press(&mut lib, &mut db, ch('A'))),
        ["Alpha", "Beta"]
    );
    // Back to groups keeps the album cursor; back again to top; Esc at top is harmless.
    press(&mut lib, &mut db, key(KeyCode::Esc));
    assert_eq!(lib.level(), Level::Groups);
    assert_eq!(lib.cursor, 0);
    press(&mut lib, &mut db, key(KeyCode::Backspace));
    assert_eq!(lib.level(), Level::Views);
    assert_eq!(lib.view, LibraryView::Albums);
    assert_eq!(
        press(&mut lib, &mut db, key(KeyCode::Esc)),
        LibOutcome::None
    );
    assert_eq!(lib.level(), Level::Views);
}

#[test]
fn artists_genres_folders() {
    let mut db = db();
    let mut lib = open(LibraryView::Artists, &mut db);
    press(&mut lib, &mut db, key(KeyCode::Enter));
    assert_eq!(lib.breadcrumb(), "LIBRARY › Artists › deroock");
    assert_eq!(lib.tracks.len(), 2);

    let mut lib = open(LibraryView::Genres, &mut db);
    press(&mut lib, &mut db, key(KeyCode::Enter)); // Ambient
    assert_eq!(lib.tracks[0].title, "Ça va 曲名");

    let mut lib = open(LibraryView::Folders, &mut db);
    press(&mut lib, &mut db, ch('G')); // last folder: /music/other
    press(&mut lib, &mut db, ch('l'));
    assert_eq!(lib.tracks.len(), 1);
    press(&mut lib, &mut db, ch('h'));
    assert_eq!(lib.level(), Level::Groups);
}

#[test]
fn all_tracks_sort_cycles() {
    let mut db = db();
    let mut lib = open(LibraryView::AllTracks, &mut db);
    assert_eq!(lib.level(), Level::Tracks);
    assert_eq!(lib.tracks.len(), 4);
    assert_eq!(lib.tracks[0].title, "Alpha");
    let o = press(&mut lib, &mut db, ch('s'));
    assert_eq!(o, LibOutcome::Status("Sort: Artist".into()));
    let o = press(&mut lib, &mut db, ch('s'));
    assert_eq!(o, LibOutcome::Status("Sort: Album".into()));
    assert_eq!(lib.tracks[0].album.as_deref(), Some("ROOCK Fixtures"));
    for _ in 0..4 {
        press(&mut lib, &mut db, ch('s'));
    }
    assert_eq!(lib.sort, Default::default());
}

#[test]
fn favorites_and_recent() {
    let mut db = db();
    let lib = open(LibraryView::Favorites, &mut db);
    assert!(lib.tracks.is_empty());
    assert!(render_lib(&lib, 60, 12).contains("No favorites yet"));
    db.toggle_favorite(Path::new("/music/fx/01 alpha.flac"))
        .unwrap();
    let mut lib = open(LibraryView::Favorites, &mut db);
    assert_eq!(lib.tracks.len(), 1);
    let o = press(&mut lib, &mut db, key(KeyCode::Enter));
    assert_eq!(titles(&o), ["Alpha"]);
    // ♥ shows in other lists too.
    let lib = open(LibraryView::AllTracks, &mut db);
    assert!(render_lib(&lib, 80, 12).contains("♥ Alpha"));

    db.record_play(Path::new("/music/loose.wav")).unwrap();
    db.record_play(Path::new("/music/fx/02 beta.flac")).unwrap();
    let mut lib = open(LibraryView::Recent, &mut db);
    let o = press(&mut lib, &mut db, key(KeyCode::Enter));
    assert_eq!(titles(&o), ["Beta", "loose"]);
}

#[test]
fn search_typing_consumes_keys() {
    let mut db = db();
    let mut lib = LibraryBrowser::default();
    lib.refresh(&db);
    // App opens search like this (Action::Search).
    lib.search = Some(String::new());
    assert!(lib.is_typing());
    assert!(render_lib(&lib, 60, 12).contains("Type to search"));
    // q, space, n, p, +, v would be global shortcuts: all go into the query.
    typ(&mut lib, &mut db, "q n+v");
    assert_eq!(lib.search.as_deref(), Some("q n+v"));
    assert!(lib.tracks.is_empty());
    assert!(render_lib(&lib, 60, 12).contains("No matches"));
    assert_eq!(
        press(&mut lib, &mut db, key(KeyCode::Tab)),
        LibOutcome::None
    );
    clear(&mut lib, &mut db);
    assert_eq!(lib.search.as_deref(), Some(""));
    typ(&mut lib, &mut db, "ça 曲");
    assert_eq!(lib.tracks.len(), 1);
    assert!(render_lib(&lib, 60, 12).contains("1 results"));
    // Enter keeps results, leaves typing; Enter again plays.
    press(&mut lib, &mut db, key(KeyCode::Enter));
    assert!(!lib.is_typing());
    let o = press(&mut lib, &mut db, key(KeyCode::Enter));
    assert_eq!(titles(&o), ["Ça va 曲名"]);
    assert_eq!(press(&mut lib, &mut db, ch(' ')), LibOutcome::Unhandled);
    // `/` resumes typing, Esc closes and restores the view.
    press(&mut lib, &mut db, ch('/'));
    assert!(lib.is_typing());
    typ(&mut lib, &mut db, "x");
    assert_eq!(lib.search.as_deref(), Some("ça 曲x"));
    press(&mut lib, &mut db, key(KeyCode::Esc));
    assert_eq!(lib.search, None);
    assert_eq!(lib.level(), Level::Views);

    // Live update: deroock matches 2, then narrowing.
    lib.search = Some(String::new());
    typ(&mut lib, &mut db, "DEROOCK");
    assert_eq!(lib.tracks.len(), 2);
    typ(&mut lib, &mut db, " bet");
    assert_eq!(lib.tracks.len(), 1);
    // Empty query + Enter closes.
    clear(&mut lib, &mut db);
    press(&mut lib, &mut db, key(KeyCode::Enter));
    assert_eq!(lib.search, None);
}

#[test]
fn unhandled_global_keys() {
    let mut db = db();
    let mut lib = LibraryBrowser::default();
    lib.refresh(&db);
    for k in [
        ch(' '),
        ch('+'),
        ch('-'),
        ch('v'),
        ch('n'),
        ch('p'),
        ch('m'),
        ch('q'),
        ch('?'),
        key(KeyCode::Tab),
        key(KeyCode::BackTab),
        key(KeyCode::Left),
    ] {
        assert_eq!(press(&mut lib, &mut db, k), LibOutcome::Unhandled, "{k:?}");
    }
    // In a non-playlist track list n is still next track.
    let mut lib = open(LibraryView::AllTracks, &mut db);
    assert_eq!(press(&mut lib, &mut db, ch('n')), LibOutcome::Unhandled);
    assert_eq!(press(&mut lib, &mut db, ch('K')), LibOutcome::Unhandled);
}

#[test]
fn playlist_crud() {
    let mut db = db();
    let mut lib = open(LibraryView::Playlists, &mut db);
    assert!(render_lib(&lib, 70, 12).contains("No playlists"));
    // n: inline name prompt; typed keys (incl. q, space) don't leak.
    press(&mut lib, &mut db, ch('n'));
    assert!(lib.is_prompting());
    typ(&mut lib, &mut db, "Mix q");
    assert!(render_lib(&lib, 70, 12).contains("New playlist name: Mix q"));
    let o = press(&mut lib, &mut db, key(KeyCode::Enter));
    assert_eq!(o, LibOutcome::Status("Created playlist 'Mix q'".into()));
    assert_eq!(db.playlists().unwrap().len(), 1);
    // Esc cancels a prompt.
    press(&mut lib, &mut db, ch('n'));
    typ(&mut lib, &mut db, "nope");
    press(&mut lib, &mut db, key(KeyCode::Esc));
    assert!(!lib.is_prompting());
    assert_eq!(db.playlists().unwrap().len(), 1);

    // p from a track list adds the track under cursor (pick by number).
    let mut all = open(LibraryView::AllTracks, &mut db);
    for title in ["Alpha", "Beta", "loose"] {
        let i = all.tracks.iter().position(|t| t.title == title).unwrap();
        all.cursor = i;
        press(&mut all, &mut db, ch('p'));
        assert!(render_lib(&all, 70, 12).contains("1. Mix q"));
        typ(&mut all, &mut db, "1");
        let o = press(&mut all, &mut db, key(KeyCode::Enter));
        assert_eq!(
            o,
            LibOutcome::Status("✓ 'Mix q' · +1 added · u undo".into())
        );
    }
    // By new name creates a playlist.
    press(&mut all, &mut db, ch('p'));
    typ(&mut all, &mut db, "Fresh");
    press(&mut all, &mut db, key(KeyCode::Enter));
    assert_eq!(db.playlists().unwrap().len(), 2);

    // Inside "Mix q": reorder, remove, play.
    lib.refresh(&db);
    press(&mut lib, &mut db, ch('j')); // "Mix q" sorts after "Fresh"
    press(&mut lib, &mut db, key(KeyCode::Enter));
    assert_eq!(lib.breadcrumb(), "LIBRARY › Playlists › Mix q");
    let names = |lib: &LibraryBrowser| -> Vec<String> {
        lib.tracks.iter().map(|t| t.title.clone()).collect()
    };
    assert_eq!(names(&lib), ["Alpha", "Beta", "loose"]);
    press(&mut lib, &mut db, ch('J'));
    assert_eq!(names(&lib), ["Beta", "Alpha", "loose"]);
    assert_eq!(lib.cursor, 1);
    press(&mut lib, &mut db, ch('K'));
    press(&mut lib, &mut db, ch('K')); // already at top: no-op
    assert_eq!(names(&lib), ["Alpha", "Beta", "loose"]);
    press(&mut lib, &mut db, ch('j'));
    press(&mut lib, &mut db, key(KeyCode::Delete));
    assert_eq!(names(&lib), ["Alpha", "loose"]);
    press(&mut lib, &mut db, ch('D'));
    assert_eq!(names(&lib), ["Alpha"]);
    let o = press(&mut lib, &mut db, key(KeyCode::Enter));
    assert_eq!(titles(&o), ["Alpha"]);

    // Rename (prompt prefilled with the current name).
    press(&mut lib, &mut db, key(KeyCode::Esc));
    press(&mut lib, &mut db, ch('r'));
    clear(&mut lib, &mut db);
    typ(&mut lib, &mut db, "Renamed ✓");
    press(&mut lib, &mut db, key(KeyCode::Enter));
    assert!(
        db.playlists()
            .unwrap()
            .iter()
            .any(|p| p.name == "Renamed ✓")
    );

    // Delete needs y; n and other keys cancel/consume.
    let before = db.playlists().unwrap().len();
    press(&mut lib, &mut db, ch('x'));
    assert_eq!(press(&mut lib, &mut db, ch('q')), LibOutcome::None);
    press(&mut lib, &mut db, ch('n'));
    assert_eq!(db.playlists().unwrap().len(), before);
    press(&mut lib, &mut db, key(KeyCode::Delete));
    assert!(render_lib(&lib, 70, 12).contains("? (y/n)"));
    let o = press(&mut lib, &mut db, ch('y'));
    assert!(matches!(o, LibOutcome::Status(s) if s.starts_with("Deleted playlist")));
    assert_eq!(db.playlists().unwrap().len(), before - 1);
}

#[test]
fn save_queue_export_import() {
    let mut db = db();
    let queue: Vec<TrackInfo> = ["sine.flac", "sine.mp3", "untagged file ü.wav"]
        .iter()
        .map(|n| TrackInfo::from_path(fixture(n)))
        .collect();
    let mut lib = open(LibraryView::Playlists, &mut db);
    assert_eq!(
        lib.handle_key(&ch('w'), &mut db, &[]),
        LibOutcome::Status("Queue is empty".into())
    );
    lib.handle_key(&ch('w'), &mut db, &queue);
    typ(&mut lib, &mut db, "Queue snap");
    let o = lib.handle_key(&key(KeyCode::Enter), &mut db, &queue);
    assert_eq!(
        o,
        LibOutcome::Status("✓ 'Queue snap' · +3 added · u undo".into())
    );
    let pl = &db.playlists().unwrap()[0];
    assert_eq!(pl.tracks, 3);

    // Export: default path suggested, replaced with a tempdir path.
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("snap ü.m3u8");
    press(&mut lib, &mut db, ch('e'));
    assert!(render_lib(&lib, 120, 12).contains("Queue snap.m3u8"));
    clear(&mut lib, &mut db);
    typ(&mut lib, &mut db, out.to_str().unwrap());
    let o = press(&mut lib, &mut db, key(KeyCode::Enter));
    assert!(
        matches!(&o, LibOutcome::Status(s) if s.starts_with("Exported 3")),
        "{o:?}"
    );
    let paths = playlist::read_m3u(&out).unwrap();
    let want: Vec<PathBuf> = queue.iter().map(|t| t.path.clone()).collect();
    assert_eq!(paths, want);

    // Refuses non-playlist extensions (never overwrite audio or random files).
    press(&mut lib, &mut db, ch('e'));
    clear(&mut lib, &mut db);
    typ(
        &mut lib,
        &mut db,
        dir.path().join("x.flac").to_str().unwrap(),
    );
    let o = press(&mut lib, &mut db, key(KeyCode::Enter));
    assert!(matches!(o, LibOutcome::Status(s) if s.starts_with("Error")));

    // Import (from inside the playlist too) returns the paths for the app to scan.
    press(&mut lib, &mut db, key(KeyCode::Enter));
    assert_eq!(lib.level(), Level::Tracks);
    press(&mut lib, &mut db, ch('i'));
    clear(&mut lib, &mut db);
    typ(&mut lib, &mut db, out.to_str().unwrap());
    let o = press(&mut lib, &mut db, key(KeyCode::Enter));
    assert_eq!(o, LibOutcome::ImportPaths(want));
    // Missing file: status, no panic.
    press(&mut lib, &mut db, ch('i'));
    typ(&mut lib, &mut db, "/definitely/not/here.m3u");
    let o = press(&mut lib, &mut db, key(KeyCode::Enter));
    assert!(matches!(o, LibOutcome::Status(s) if s.starts_with("Error")));
}

#[test]
fn helpers() {
    assert!(
        library::default_export_path("a/b:c")
            .to_string_lossy()
            .ends_with("a_b_c.m3u8")
    );
    assert!(
        library::default_export_path("..")
            .to_string_lossy()
            .ends_with("playlist.m3u8")
    );
    if let Some(h) = std::env::home_dir() {
        assert_eq!(library::expand_tilde("~/x.m3u"), h.join("x.m3u"));
    }
    assert_eq!(library::expand_tilde("/a/~b"), PathBuf::from("/a/~b"));
}

const SIZES: [(u16, u16); 10] = [
    (0, 0),
    (1, 1),
    (2, 2),
    (5, 3),
    (10, 4),
    (20, 6),
    (40, 12),
    (80, 24),
    (120, 40),
    (250, 80),
];

#[test]
fn render_every_view_any_size() {
    let mut full = db();
    let mut empty = Library::open_in_memory().unwrap();
    for db in [&mut full, &mut empty] {
        let mut states = Vec::new();
        let mut top = LibraryBrowser::default();
        top.refresh(db);
        states.push(top);
        for v in library::VIEWS {
            let mut lib = open(v, db);
            states.push(lib.clone());
            press(&mut lib, db, key(KeyCode::Enter));
            states.push(lib.clone());
            press(&mut lib, db, ch('p'));
            states.push(lib);
        }
        let mut s = LibraryBrowser::default();
        s.search = Some("ü".into());
        states.push(s.clone());
        typ(&mut s, db, "曲");
        states.push(s);
        let mut e = LibraryBrowser::default();
        e.error = Some("disk on fire ".repeat(20));
        e.search = Some("x".repeat(300));
        states.push(e);
        for st in &states {
            for (w, h) in SIZES {
                for focused in [true, false] {
                    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
                    term.draw(|f| {
                        library::render(f, f.area(), st, &Theme::by_name("nord"), focused)
                    })
                    .unwrap();
                }
            }
        }
    }
    let top = {
        let mut l = LibraryBrowser::default();
        l.refresh(&empty);
        l
    };
    assert!(render_lib(&top, 60, 16).contains("Library is empty — press O to add music"));
    let mut l = LibraryBrowser::default();
    l.refresh(&full);
    let t = render_lib(&l, 60, 16);
    assert!(t.contains("▸ All tracks"), "{t}");
    assert!(t.contains("Albums"));
    // No per-level hint row in the body: hints live in the bottom border (UI_SPEC §4.8).
    assert!(!render_lib(&l, 37, 17).contains("Enter open"));
}

#[test]
fn full_app_with_library_focus() {
    let mut db = db();
    let mut app = App::new(Config::default());
    app.focus = Panel::Library;
    app.library = open(LibraryView::Albums, &mut db);
    press(&mut app.library, &mut db, key(KeyCode::Enter));
    app.now_playing = app.library.tracks.first().cloned();
    app.now_playing_favorite = true;
    for (w, h) in SIZES.into_iter().chain([(79, 19), (100, 30)]) {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| ui::draw(f, &app)).unwrap();
    }
    let mut term = Terminal::new(TestBackend::new(120, 40)).unwrap();
    term.draw(|f| ui::draw(f, &app)).unwrap();
    let s = dump(&term);
    assert!(s.contains("LIBRARY › Albums › ROOCK Fixtures"), "{s}");
    assert!(s.contains("♥ Alpha"));
    assert!(!s.contains("QUEUE"));
    assert!(s.contains("[TAB] Library"));
    // Compact layout shows the library too.
    let mut term = Terminal::new(TestBackend::new(60, 15)).unwrap();
    term.draw(|f| ui::draw(f, &app)).unwrap();
    assert!(dump(&term).contains("LIBRARY"));
}

/// `cargo test --test ui_library dump -- --ignored --nocapture` prints sample frames.
#[test]
#[ignore]
fn dump_frames() {
    let mut db = db();
    db.toggle_favorite(Path::new("/music/fx/01 alpha.flac"))
        .unwrap();
    let mut top = LibraryBrowser::default();
    top.refresh(&db);
    println!("{}", render_lib(&top, 50, 14));
    let lib = open(LibraryView::AllTracks, &mut db);
    println!("{}", render_lib(&lib, 90, 10));
    println!("{}", render_lib(&lib, 44, 10));
    let mut lib = open(LibraryView::Playlists, &mut db);
    press(&mut lib, &mut db, ch('n'));
    typ(&mut lib, &mut db, "Night drive");
    println!("{}", render_lib(&lib, 60, 10));
    lib.search = Some(String::new());
    let mut s = LibraryBrowser::default();
    s.search = Some(String::new());
    typ(&mut s, &mut db, "roock");
    println!("{}", render_lib(&s, 60, 10));
}
