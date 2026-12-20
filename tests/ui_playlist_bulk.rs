//! Library bulk add: `P`, marks, duplicate prompt, `w` onto an existing name, large-batch
//! confirm, undo and remove-duplicates, rendered at 110x32, 80x24 and 50x15.

use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use roock::app::{App, Panel};
use roock::config::Config;
use roock::library::database::{DupMode, Library};
use roock::types::TrackInfo;
use roock::ui::library::{self, LibOutcome, LibraryBrowser, LibraryView};
use roock::ui::{self, theme::Theme};

const SIZES: [(u16, u16); 3] = [(110, 32), (80, 24), (50, 15)];

fn t(path: &str, title: &str, secs: u64) -> TrackInfo {
    TrackInfo {
        path: PathBuf::from(path),
        title: title.into(),
        artist: Some("deroock".into()),
        duration: Some(Duration::from_secs(secs)),
        ..Default::default()
    }
}

fn db() -> Library {
    let mut db = Library::open_in_memory().unwrap();
    db.upsert_tracks(&[
        t("/music/a.flac", "Alpha", 100),
        t("/music/b.flac", "Beta", 110),
        t("/music/c.flac", "Gamma", 120),
        t("/music/d.flac", "Delta", 130),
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
        press(lib, db, ch(c));
    }
}

fn enter(lib: &mut LibraryBrowser, db: &mut Library) -> LibOutcome {
    press(lib, db, key(KeyCode::Enter))
}

fn status(s: &str) -> LibOutcome {
    LibOutcome::Status(s.into())
}

fn open(view: LibraryView, db: &mut Library) -> LibraryBrowser {
    let mut lib = LibraryBrowser::default();
    lib.refresh(db);
    while lib.view != view {
        press(&mut lib, db, key(KeyCode::Down));
    }
    enter(&mut lib, db);
    lib
}

fn render(lib: &LibraryBrowser, w: u16, h: u16) -> String {
    let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
    term.draw(|f| library::render(f, f.area(), lib, &Theme::by_name("cyberpunk"), true))
        .unwrap();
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

/// `needle` visible at every target size (prefix only where the line is cut).
fn visible_everywhere(lib: &LibraryBrowser, needle: &str) {
    for (w, h) in SIZES {
        let s = render(lib, w, h);
        let cut: String = needle.chars().take(w as usize - 4).collect();
        assert!(s.contains(&cut), "{w}x{h} lacks {cut:?}:\n{s}");
    }
}

fn titles(db: &Library, name: &str) -> Vec<String> {
    let id = db
        .playlists()
        .unwrap()
        .iter()
        .find(|p| p.name == name)
        .unwrap()
        .id;
    db.playlist_tracks(id)
        .unwrap()
        .into_iter()
        .map(|t| t.title)
        .collect()
}

#[test]
fn shift_p_adds_every_listed_track_then_flags_duplicates() {
    let mut db = db();
    let mut lib = open(LibraryView::AllTracks, &mut db);
    let shown: Vec<String> = lib.tracks.iter().map(|t| t.title.clone()).collect();
    press(&mut lib, &mut db, ch('P'));
    visible_everywhere(&lib, "Add 4 tracks to # or new name");
    typ(&mut lib, &mut db, "Mix");
    assert_eq!(
        enter(&mut lib, &mut db),
        status("✓ 'Mix' · +4 added · u undo")
    );
    assert_eq!(titles(&db, "Mix"), shown, "on-screen order");

    // Again into the same playlist (by number): all four are exact duplicates.
    press(&mut lib, &mut db, ch('P'));
    typ(&mut lib, &mut db, "1");
    assert_eq!(enter(&mut lib, &mut db), LibOutcome::None);
    visible_everywhere(&lib, "Duplicates in 'Mix': 4 same file · 0 similar");
    visible_everywhere(&lib, "Alpha · deroock");
    let s = render(&lib, 110, 32);
    assert!(s.contains("Enter skip all · r replace all · e review each · Esc cancel"));
    assert!(s.contains("same file #1"), "{s}");
    // Enter = skip all (default).
    assert_eq!(
        enter(&mut lib, &mut db),
        status("already in 'Mix' · no change")
    );
    assert_eq!(titles(&db, "Mix").len(), 4);
}

#[test]
fn marks_toggle_show_count_add_in_screen_order_and_clear() {
    let mut db = db();
    let mut lib = open(LibraryView::AllTracks, &mut db);
    lib.cursor = 3;
    press(&mut lib, &mut db, ch('c'));
    lib.cursor = 0;
    press(&mut lib, &mut db, key(KeyCode::Insert));
    assert_eq!(lib.cursor, 1, "mark moves down");
    press(&mut lib, &mut db, ch('c'));
    press(&mut lib, &mut db, key(KeyCode::Up));
    press(&mut lib, &mut db, ch('c')); // unmark row 1 again
    assert_eq!(lib.marked(), 2);
    visible_everywhere(&lib, "✓2 marked");
    let s = render(&lib, 80, 24);
    assert!(s.contains(&format!("✓ {}", lib.tracks[0].title)), "{s}");

    let want = vec![lib.tracks[0].title.clone(), lib.tracks[3].title.clone()];
    press(&mut lib, &mut db, ch('p'));
    visible_everywhere(&lib, "Add 2 tracks to # or new name");
    typ(&mut lib, &mut db, "Picks");
    assert_eq!(
        enter(&mut lib, &mut db),
        status("✓ 'Picks' · +2 added · u undo")
    );
    assert_eq!(titles(&db, "Picks"), want);
    assert_eq!(lib.marked(), 0, "cleared after add");

    // Marks belong to one list: leaving it clears them.
    press(&mut lib, &mut db, ch('c'));
    press(&mut lib, &mut db, key(KeyCode::Esc));
    assert_eq!(lib.marked(), 0);
}

#[test]
fn review_each_duplicate() {
    let mut db = db();
    let id = db.create_playlist("Mix").unwrap();
    db.add_to_playlist(
        id,
        &[
            PathBuf::from("/music/a.flac"),
            PathBuf::from("/music/b.flac"),
        ],
    )
    .unwrap();
    let mut lib = open(LibraryView::AllTracks, &mut db);
    let batch = vec![
        t("/music/a.flac", "Alpha", 100),
        t("/music/hq/b.wav", "beta ", 111),
        t("/music/new.flac", "New", 90),
    ];
    lib.begin_add(batch.clone(), 0, &db);
    typ(&mut lib, &mut db, "mix");
    enter(&mut lib, &mut db);
    visible_everywhere(&lib, "Duplicates in 'Mix': 1 same file · 1 similar");
    // Esc cancels with no change.
    assert_eq!(
        press(&mut lib, &mut db, key(KeyCode::Esc)),
        status("Add cancelled · no change")
    );
    assert_eq!(titles(&db, "Mix"), ["Alpha", "Beta"]);

    lib.begin_add(batch, 0, &db);
    typ(&mut lib, &mut db, "1");
    enter(&mut lib, &mut db);
    press(&mut lib, &mut db, ch('e'));
    let s = render(&lib, 110, 32);
    assert!(
        s.contains("↑↓ move · s skip · r replace · b keep both"),
        "{s}"
    );
    assert!(s.contains("same file #1 · skip"), "{s}");
    assert!(s.contains("similar #2 · skip"), "{s}");
    visible_everywhere(&lib, "s skip");
    // b is refused for exact duplicates.
    press(&mut lib, &mut db, ch('b'));
    assert!(render(&lib, 110, 32).contains("same file #1 · skip"));
    press(&mut lib, &mut db, ch('r'));
    press(&mut lib, &mut db, key(KeyCode::Down));
    press(&mut lib, &mut db, ch('b'));
    let s = render(&lib, 110, 32);
    assert!(s.contains("same file #1 · replace") && s.contains("similar #2 · keep both"));
    assert_eq!(
        enter(&mut lib, &mut db),
        status("✓ 'Mix' · +2 added · 1 replaced · u undo")
    );
    assert_eq!(titles(&db, "Mix"), ["Beta", "Alpha", "beta ", "New"]);

    // Undo restores the exact previous order, once.
    assert_eq!(
        press(&mut lib, &mut db, ch('u')),
        status("Undone: 'Mix' restored")
    );
    assert_eq!(titles(&db, "Mix"), ["Alpha", "Beta"]);
    assert_eq!(press(&mut lib, &mut db, ch('u')), status("Nothing to undo"));
}

#[test]
fn replace_all_swaps_similar_in_place() {
    let mut db = db();
    let id = db.create_playlist("Mix").unwrap();
    db.add_to_playlist(
        id,
        &[
            PathBuf::from("/music/a.flac"),
            PathBuf::from("/music/b.flac"),
        ],
    )
    .unwrap();
    let mut lib = open(LibraryView::AllTracks, &mut db);
    lib.begin_add(vec![t("/music/hq/a.wav", "ALPHA", 101)], 0, &db);
    typ(&mut lib, &mut db, "1");
    enter(&mut lib, &mut db);
    assert_eq!(
        press(&mut lib, &mut db, ch('r')),
        status("✓ 'Mix' · +0 added · 1 replaced · u undo")
    );
    assert_eq!(titles(&db, "Mix"), ["ALPHA", "Beta"]);
}

#[test]
fn config_mode_skips_the_prompt() {
    let mut db = db();
    let mut lib = open(LibraryView::AllTracks, &mut db);
    lib.dup_mode = DupMode::Skip;
    press(&mut lib, &mut db, ch('P'));
    typ(&mut lib, &mut db, "Mix");
    enter(&mut lib, &mut db);
    press(&mut lib, &mut db, ch('P'));
    typ(&mut lib, &mut db, "1");
    assert_eq!(
        enter(&mut lib, &mut db),
        status("already in 'Mix' · no change")
    );
    assert!(!lib.is_prompting());
}

#[test]
fn replace_mode_on_identical_tracks_reports_no_change_only() {
    let mut db = db();
    let mut lib = open(LibraryView::AllTracks, &mut db);
    lib.dup_mode = DupMode::Replace;
    press(&mut lib, &mut db, ch('P'));
    typ(&mut lib, &mut db, "Mix");
    enter(&mut lib, &mut db);
    let before = titles(&db, "Mix");
    // Every exact duplicate moves to the end in the same order, so the list is identical:
    // "4 replaced" would contradict "no change".
    press(&mut lib, &mut db, ch('P'));
    typ(&mut lib, &mut db, "1");
    assert_eq!(
        enter(&mut lib, &mut db),
        status("already in 'Mix' · no change")
    );
    assert_eq!(titles(&db, "Mix"), before);
}

#[test]
fn save_queue_onto_existing_name_appends_or_replaces() {
    let mut db = db();
    let id = db.create_playlist("Mix").unwrap();
    db.add_to_playlist(id, &[PathBuf::from("/music/a.flac")])
        .unwrap();
    let queue = vec![
        t("/music/c.flac", "Gamma", 120),
        t("/music/d.flac", "Delta", 130),
    ];
    let mut lib = open(LibraryView::Playlists, &mut db);
    let w =
        |lib: &mut LibraryBrowser, db: &mut Library, k: KeyEvent| lib.handle_key(&k, db, &queue);

    w(&mut lib, &mut db, ch('w'));
    for c in "mix".chars() {
        w(&mut lib, &mut db, ch(c));
    }
    assert_eq!(w(&mut lib, &mut db, key(KeyCode::Enter)), LibOutcome::None);
    visible_everywhere(&lib, "'Mix' exists: a append · r replace · Esc cancel");
    // Typing never leaks out of the prompt.
    assert_eq!(w(&mut lib, &mut db, ch('q')), LibOutcome::None);
    assert_eq!(w(&mut lib, &mut db, key(KeyCode::Esc)), LibOutcome::None);
    assert!(!lib.is_prompting());
    assert_eq!(titles(&db, "Mix"), ["Alpha"]);

    w(&mut lib, &mut db, ch('w'));
    for c in "Mix".chars() {
        w(&mut lib, &mut db, ch(c));
    }
    w(&mut lib, &mut db, key(KeyCode::Enter));
    assert_eq!(
        w(&mut lib, &mut db, ch('a')),
        status("✓ 'Mix' · +2 added · u undo")
    );
    assert_eq!(titles(&db, "Mix"), ["Alpha", "Gamma", "Delta"]);
    assert_eq!(db.playlists().unwrap().len(), 1, "no UNIQUE failure");

    w(&mut lib, &mut db, ch('w'));
    for c in "Mix".chars() {
        w(&mut lib, &mut db, ch(c));
    }
    w(&mut lib, &mut db, key(KeyCode::Enter));
    w(&mut lib, &mut db, ch('r'));
    visible_everywhere(&lib, "Replace every track in 'Mix' with the queue? (y/n)");
    assert_eq!(
        w(&mut lib, &mut db, ch('y')),
        status("✓ 'Mix' · +2 added · −3 removed · u undo")
    );
    assert_eq!(titles(&db, "Mix"), ["Gamma", "Delta"]);
    assert_eq!(
        w(&mut lib, &mut db, ch('u')),
        status("Undone: 'Mix' restored")
    );
    assert_eq!(titles(&db, "Mix"), ["Alpha", "Gamma", "Delta"]);
}

#[test]
fn large_batch_asks_first() {
    let mut db = db();
    let mut lib = open(LibraryView::AllTracks, &mut db);
    let big: Vec<TrackInfo> = (0..201)
        .map(|i| t(&format!("/music/big/{i:03}.flac"), &format!("Big {i}"), 100))
        .collect();
    lib.begin_add(big.clone(), 0, &db);
    typ(&mut lib, &mut db, "Big");
    assert_eq!(enter(&mut lib, &mut db), LibOutcome::None);
    visible_everywhere(&lib, "Add 201 tracks to 'Big'? (y/n)");
    assert_eq!(press(&mut lib, &mut db, ch('n')), LibOutcome::None);
    // Declining a new name writes nothing, not even the playlist.
    assert!(db.playlists().unwrap().is_empty());

    lib.begin_add(big.clone(), 0, &db);
    typ(&mut lib, &mut db, "Big");
    enter(&mut lib, &mut db);
    assert_eq!(
        press(&mut lib, &mut db, key(KeyCode::Esc)),
        LibOutcome::None
    );
    assert!(db.playlists().unwrap().is_empty());

    lib.begin_add(big, 0, &db);
    typ(&mut lib, &mut db, "Big");
    enter(&mut lib, &mut db);
    assert_eq!(
        press(&mut lib, &mut db, ch('y')),
        status("✓ 'Big' · +201 added · u undo")
    );
    assert_eq!(titles(&db, "Big").len(), 201);

    // Exactly 200 adds without asking.
    let mut lib = open(LibraryView::AllTracks, &mut db);
    let two_hundred = (0..200)
        .map(|i| t(&format!("/music/two/{i:03}.flac"), "x", 1))
        .collect();
    lib.begin_add(two_hundred, 0, &db);
    typ(&mut lib, &mut db, "Two");
    assert_eq!(
        enter(&mut lib, &mut db),
        status("✓ 'Two' · +200 added · u undo")
    );
}

#[test]
fn large_queue_save_under_new_name_writes_nothing_until_yes() {
    let mut db = db();
    let mut lib = open(LibraryView::Playlists, &mut db);
    let queue: Vec<TrackInfo> = (0..250)
        .map(|i| t(&format!("/music/q/{i:03}.flac"), "q", 1))
        .collect();
    for cancel in [key(KeyCode::Esc), ch('n')] {
        lib.handle_key(&ch('w'), &mut db, &queue);
        typ(&mut lib, &mut db, "QueueSave");
        lib.handle_key(&key(KeyCode::Enter), &mut db, &queue);
        visible_everywhere(&lib, "Add 250 tracks to 'QueueSave'? (y/n)");
        assert_eq!(lib.handle_key(&cancel, &mut db, &queue), LibOutcome::None);
        assert!(db.playlists().unwrap().is_empty());
    }
    lib.handle_key(&ch('w'), &mut db, &queue);
    typ(&mut lib, &mut db, "QueueSave");
    lib.handle_key(&key(KeyCode::Enter), &mut db, &queue);
    assert_eq!(
        lib.handle_key(&ch('y'), &mut db, &queue),
        status("✓ 'QueueSave' · +250 added · u undo")
    );
    assert_eq!(titles(&db, "QueueSave").len(), 250);
}

#[test]
fn remove_duplicates_inside_playlist_with_confirm_and_undo() {
    let mut db = db();
    let id = db.create_playlist("Mix").unwrap();
    let a = PathBuf::from("/music/a.flac");
    let b = PathBuf::from("/music/b.flac");
    db.add_to_playlist(id, &[a.clone(), b.clone(), a.clone(), a])
        .unwrap();
    let mut lib = open(LibraryView::Playlists, &mut db);
    enter(&mut lib, &mut db); // into "Mix"
    press(&mut lib, &mut db, ch('U'));
    visible_everywhere(&lib, "Remove 2 duplicate(s) from 'Mix'? (y/n)");
    assert_eq!(
        press(&mut lib, &mut db, ch('y')),
        status("✓ 'Mix' · −2 removed · u undo")
    );
    assert_eq!(titles(&db, "Mix"), ["Alpha", "Beta"]);
    assert_eq!(
        press(&mut lib, &mut db, ch('U')),
        status("No duplicates in 'Mix'")
    );
    press(&mut lib, &mut db, ch('u'));
    assert_eq!(titles(&db, "Mix"), ["Alpha", "Beta", "Alpha", "Alpha"]);
}

/// Full-app layout: the library panel is ~38 columns at 80x24, so the mark count and the
/// `Esc` hint must survive there, not only in a full-width panel.
#[test]
fn full_app_keeps_mark_count_and_esc_hint() {
    let mut db = Library::open_in_memory().unwrap();
    let tracks: Vec<TrackInfo> = (1..=12)
        .map(|i| {
            t(
                &format!("/music/{i:02}.flac"),
                &format!("Track {i:02} with a fairly long title"),
                180,
            )
        })
        .collect();
    db.upsert_tracks(&tracks).unwrap();
    let id = db.create_playlist("Chill").unwrap();
    let paths: Vec<PathBuf> = tracks.iter().map(|t| t.path.clone()).collect();
    db.add_to_playlist(id, &paths).unwrap();

    let mut app = App::new(Config::default());
    app.focus = Panel::Library;
    app.library = open(LibraryView::AllTracks, &mut db);
    press(&mut app.library, &mut db, ch('c'));
    press(&mut app.library, &mut db, ch('c'));
    let frame = |app: &App, w, h| {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| ui::draw(f, app)).unwrap();
        let buf = term.backend().buffer().clone();
        (0..h)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>() + "\n")
            .collect::<String>()
    };
    for (w, h) in SIZES {
        let s = frame(&app, w, h);
        assert!(
            s.contains("✓2 marked") && s.contains("All tracks · 12"),
            "{w}x{h}:\n{s}"
        );
    }

    app.library.begin_add(tracks[..3].to_vec(), 0, &db);
    typ(&mut app.library, &mut db, "1");
    enter(&mut app.library, &mut db);
    for (w, h) in SIZES {
        let s = frame(&app, w, h);
        let hint = s.lines().any(|l| l.contains("r repl") && l.contains("Esc"));
        assert!(hint, "{w}x{h}:\n{s}");
    }
    press(&mut app.library, &mut db, ch('e'));
    for (w, h) in SIZES {
        let s = frame(&app, w, h);
        let hint = s.lines().any(|l| l.contains("b both") && l.contains("Esc"));
        assert!(hint, "{w}x{h}:\n{s}");
    }
}

/// Duplicate header in the full-app panel: both counts readable at every size, with a
/// short and a long playlist name (the name is cut, never the counts).
#[test]
fn full_app_dup_header_keeps_both_counts() {
    for name in ["L", "Late Night Drive Through Neon Rain And Static 2026"] {
        let mut db = db();
        let id = db.create_playlist(name).unwrap();
        let paths = ["a", "b", "c"].map(|s| PathBuf::from(format!("/music/{s}.flac")));
        db.add_to_playlist(id, &paths).unwrap();
        let mut app = App::new(Config::default());
        app.focus = Panel::Library;
        app.library = open(LibraryView::AllTracks, &mut db);
        let batch = vec![
            t("/music/a.flac", "Alpha", 100),
            t("/music/b.flac", "Beta", 110),
            t("/music/hq/c.wav", "gamma", 121),
        ];
        app.library.begin_add(batch, 0, &db);
        typ(&mut app.library, &mut db, "1");
        enter(&mut app.library, &mut db);
        for (w, h) in SIZES {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| ui::draw(f, &app)).unwrap();
            let buf = term.backend().buffer();
            let s: String = (0..h)
                .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>() + "\n")
                .collect();
            let header = s
                .lines()
                .find(|l| l.contains("2 same") && l.contains("1 sim"));
            assert!(header.is_some(), "{name:?} {w}x{h}:\n{s}");
            println!("{w}x{h} {}", header.unwrap().trim());
            if name == "L" {
                assert!(header.unwrap().contains("'L': 2 same"), "{w}x{h}:\n{s}");
            } else {
                assert!(header.unwrap().contains("'Late"), "{w}x{h}:\n{s}");
            }
        }
    }
}

/// `cargo test --test ui_playlist_bulk -- --ignored --nocapture` prints the prompts.
#[test]
#[ignore]
fn dump_frames() {
    let mut db = db();
    let id = db.create_playlist("Mix").unwrap();
    db.add_to_playlist(
        id,
        &[
            PathBuf::from("/music/a.flac"),
            PathBuf::from("/music/b.flac"),
        ],
    )
    .unwrap();
    let mut lib = open(LibraryView::AllTracks, &mut db);
    lib.cursor = 2;
    press(&mut lib, &mut db, ch('c'));
    for (w, h) in SIZES {
        println!("{}", render(&lib, w, h));
    }
    let batch = vec![
        t("/music/a.flac", "Alpha", 100),
        t("/music/hq/b.wav", "beta ", 111),
    ];
    lib.begin_add(batch, 0, &db);
    typ(&mut lib, &mut db, "1");
    enter(&mut lib, &mut db);
    press(&mut lib, &mut db, ch('e'));
    press(&mut lib, &mut db, ch('r'));
    for (w, h) in SIZES {
        println!("{}", render(&lib, w, h));
    }
}

#[test]
fn undo_refused_after_other_edit() {
    let mut db = db();
    let mut lib = open(LibraryView::AllTracks, &mut db);
    press(&mut lib, &mut db, ch('P'));
    typ(&mut lib, &mut db, "Mix");
    enter(&mut lib, &mut db);
    let id = db.playlists().unwrap()[0].id;
    db.remove_from_playlist(id, 0).unwrap();
    assert_eq!(
        press(&mut lib, &mut db, ch('u')),
        status("Cannot undo: playlist changed since")
    );
    assert_eq!(titles(&db, "Mix").len(), 3);
}
