//! T11: SQLite library, playlists, M3U, session.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use roock::library::database::{AlbumRow, Library, Session, SortKey};
use roock::library::playlist::{read_m3u, write_m3u};
use roock::types::TrackInfo;

fn t(path: &str, title: &str, artist: Option<&str>, album: Option<&str>) -> TrackInfo {
    TrackInfo {
        path: PathBuf::from(path),
        title: title.into(),
        artist: artist.map(Into::into),
        album: album.map(Into::into),
        ..Default::default()
    }
}

fn titles(v: &[TrackInfo]) -> Vec<&str> {
    v.iter().map(|t| t.title.as_str()).collect()
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

#[test]
fn schema_created_and_reopen_persists() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("nested/deeper/library.db");
    {
        let mut lib = Library::open(&db).unwrap();
        lib.upsert_tracks(&[t("/m/a.mp3", "A", Some("X"), None)])
            .unwrap();
        let id = lib.create_playlist("Mix").unwrap();
        lib.add_to_playlist(id, &[PathBuf::from("/m/a.mp3")])
            .unwrap();
        lib.set_favorite(Path::new("/m/a.mp3"), true).unwrap();
    }
    let lib = Library::open(&db).unwrap();
    assert_eq!(lib.track_count().unwrap(), 1);
    assert_eq!(lib.playlists().unwrap()[0].tracks, 1);
    assert_eq!(lib.favorites().unwrap().len(), 1);
    let raw = rusqlite::Connection::open(&db).unwrap();
    let v: i64 = raw
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, roock::library::database::SCHEMA_VERSION);
    let mode: String = raw
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
}

#[test]
fn v1_db_migrates_and_treats_stem_titles_as_untagged() {
    use roock::library::database::DupKind;
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("lib.db");
    let id = {
        let mut lib = Library::open(&db).unwrap();
        lib.upsert_tracks(&[
            t("/m/A/01.flac", "01", Some("Band"), None),
            t("/m/A/Song.flac", "Song", Some("Band"), None),
        ])
        .unwrap();
        let id = lib.create_playlist("Mix").unwrap();
        lib.add_to_playlist(id, &["/m/A/01.flac".into(), "/m/A/Song.flac".into()])
            .unwrap();
        id
    };
    // Downgrade to the v1 layout (no tag flag); the migration must decide from the stem.
    let raw = rusqlite::Connection::open(&db).unwrap();
    raw.execute_batch(
        "UPDATE tracks SET title = 'Tagged' WHERE path = '/m/A/Song.flac';
         ALTER TABLE tracks DROP COLUMN title_from_file; PRAGMA user_version = 1;",
    )
    .unwrap();
    drop(raw);
    let lib = Library::open(&db).unwrap();
    let flags: Vec<bool> = lib
        .playlist_tracks(id)
        .unwrap()
        .iter()
        .map(|t| t.title_from_file)
        .collect();
    assert_eq!(flags, [true, false]);
    let plan = lib
        .plan_add(
            id,
            vec![
                t("/m/B/01.flac", "01", Some("Band"), None),
                t("/m/B/x.flac", "Tagged", Some("Band"), None),
            ],
        )
        .unwrap();
    let kinds: Vec<_> = plan.dups.iter().map(|d| (d.index, d.kind)).collect();
    assert_eq!(kinds, [(1, DupKind::Possible)]);
}

#[test]
fn newer_schema_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("lib.db");
    drop(Library::open(&db).unwrap());
    rusqlite::Connection::open(&db)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    assert!(Library::open(&db).is_err());
}

#[test]
fn corrupt_db_file_is_err() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("lib.db");
    std::fs::write(&db, vec![0x5Au8; 8192]).unwrap();
    assert!(Library::open(&db).is_err());
    // File is left untouched.
    assert_eq!(std::fs::read(&db).unwrap(), vec![0x5Au8; 8192]);
}

#[test]
fn upsert_dedups_and_updates_metadata() {
    let mut lib = Library::open_in_memory().unwrap();
    let n = lib
        .upsert_tracks(&[
            t("/m/a.mp3", "Old", None, None),
            t("/m/a.mp3", "Newer", None, None),
            t("/m/b.mp3", "B", None, None),
        ])
        .unwrap();
    assert_eq!(n, 2);
    assert_eq!(lib.track_count().unwrap(), 2);
    let mut a = t("/m/a.mp3", "Rescanned", Some("Art"), Some("Alb"));
    a.duration = Some(Duration::from_millis(123_456));
    a.year = Some(1999);
    a.channels = Some(2);
    a.size = 42;
    lib.upsert_tracks(&[a.clone()]).unwrap();
    assert_eq!(lib.track_count().unwrap(), 2);
    let got = lib.all_tracks(SortKey::Path).unwrap();
    assert_eq!(got[0], a);
}

#[test]
fn bench_10k_insert_and_search() {
    let tracks: Vec<TrackInfo> = (0..10_000)
        .map(|i| {
            let mut x = t(
                &format!(
                    "/music/artist {}/album {}/{i:05} song.flac",
                    i % 200,
                    i % 1000
                ),
                &format!("Song {i}"),
                Some(&format!("Artist {}", i % 200)),
                Some(&format!("Album {}", i % 1000)),
            );
            x.genre = Some(format!("Genre {}", i % 20));
            x.track_no = Some((i % 12) as u32 + 1);
            x.duration = Some(Duration::from_secs(180 + (i % 120) as u64));
            x
        })
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(&dir.path().join("bench.db")).unwrap();

    let t0 = Instant::now();
    assert_eq!(lib.upsert_tracks(&tracks).unwrap(), 10_000);
    let insert = t0.elapsed();

    let t0 = Instant::now();
    let hits = lib.search("artist 199 song", 100_000).unwrap();
    let search = t0.elapsed();
    assert!(hits.len() >= 50, "{}", hits.len());
    assert!(
        hits.iter()
            .all(|h| format!("{} {}", h.title, h.path.display()).contains("199"))
    );

    let t0 = Instant::now();
    let all = lib.all_tracks(SortKey::Artist).unwrap();
    let all_t = t0.elapsed();
    assert_eq!(all.len(), 10_000);

    let t0 = Instant::now();
    assert_eq!(lib.artists().unwrap().len(), 200);
    assert_eq!(lib.albums().unwrap().len(), 1000);
    assert_eq!(lib.folders().unwrap().len(), 1000);
    let agg = t0.elapsed();

    let t0 = Instant::now();
    lib.upsert_tracks(&tracks).unwrap();
    let rescan = t0.elapsed();

    println!(
        "BENCH 10k: insert {} ms, rescan upsert {} ms, search {} ms, all_tracks {} ms, \
         artists+albums+folders {} ms",
        insert.as_millis(),
        rescan.as_millis(),
        search.as_millis(),
        all_t.as_millis(),
        agg.as_millis()
    );
    assert!(insert < Duration::from_secs(10), "insert took {insert:?}");
    assert!(search < Duration::from_secs(2), "search took {search:?}");
}

#[test]
fn search_escapes_wildcards_and_ands_words() {
    let mut lib = Library::open_in_memory().unwrap();
    lib.upsert_tracks(&[
        t("/m/1.mp3", "100% Pure", Some("Band"), None),
        t("/m/2.mp3", "1000 Pure", Some("Band"), None),
        t("/m/3.mp3", "a_b", None, None),
        t("/m/4.mp3", "axb", None, None),
        t("/m/5.mp3", "Night Drive", Some("Kavinsky"), Some("Outrun")),
        t("/m/6.mp3", "Night Call", Some("Kavinsky"), None),
        t("/m/7.mp3", r"back\slash", None, None),
    ])
    .unwrap();
    assert_eq!(titles(&lib.search("100%", 10).unwrap()), ["100% Pure"]);
    assert_eq!(titles(&lib.search("a_b", 10).unwrap()), ["a_b"]);
    assert_eq!(titles(&lib.search(r"k\s", 10).unwrap()), [r"back\slash"]);
    assert_eq!(
        titles(&lib.search("night kavinsky outrun", 10).unwrap()),
        ["Night Drive"]
    );
    assert_eq!(lib.search("NIGHT kav", 10).unwrap().len(), 2);
    assert_eq!(lib.search("night", 1).unwrap().len(), 1);
    // Path is searchable too.
    assert_eq!(titles(&lib.search("/m/4", 10).unwrap()), ["axb"]);
    assert_eq!(lib.search("", 100).unwrap().len(), 7);
}

#[test]
fn search_unicode_case_insensitive() {
    let mut lib = Library::open_in_memory().unwrap();
    lib.upsert_tracks(&[
        t("/m/1.flac", "Søren's Song", Some("ØYSTEIN"), None),
        t("/m/2.flac", "日本語のうた", None, Some("Ébène")),
    ])
    .unwrap();
    assert_eq!(lib.search("SØREN", 10).unwrap().len(), 1);
    assert_eq!(lib.search("øystein", 10).unwrap().len(), 1);
    assert_eq!(lib.search("日本語", 10).unwrap().len(), 1);
    assert_eq!(lib.search("ébène", 10).unwrap().len(), 1);
    assert_eq!(lib.search("ÉBÈNE", 10).unwrap().len(), 1);
}

#[test]
fn sort_orders() {
    let mut lib = Library::open_in_memory().unwrap();
    let mut a = t("/z/a.mp3", "bravo", Some("Zed"), Some("Alpha"));
    a.track_no = Some(2);
    a.duration = Some(Duration::from_secs(300));
    let mut b = t("/y/b.mp3", "Alpha", Some("abba"), Some("Beta"));
    b.duration = Some(Duration::from_secs(100));
    let mut c = t("/x/c.mp3", "charlie", Some("Zed"), Some("Alpha"));
    c.track_no = Some(1);
    c.disc_no = Some(1);
    let mut d = t("/w/d.mp3", "delta", None, None);
    d.duration = Some(Duration::from_secs(200));
    lib.upsert_tracks(&[a]).unwrap();
    lib.upsert_tracks(&[b, c, d]).unwrap();
    let order = |k| {
        lib.all_tracks(k)
            .unwrap()
            .into_iter()
            .map(|t| t.title)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        order(SortKey::Title),
        ["Alpha", "bravo", "charlie", "delta"]
    );
    assert_eq!(
        order(SortKey::Artist),
        ["Alpha", "charlie", "bravo", "delta"]
    );
    assert_eq!(
        order(SortKey::Album),
        ["charlie", "bravo", "Alpha", "delta"]
    );
    assert_eq!(
        order(SortKey::Duration),
        ["Alpha", "delta", "bravo", "charlie"]
    );
    assert_eq!(order(SortKey::Path), ["delta", "charlie", "Alpha", "bravo"]);
    // Same second: later insert (higher id) first; `bravo` was inserted first.
    assert_eq!(order(SortKey::Added).last().unwrap(), "bravo");
}

#[test]
fn aggregates_and_filters() {
    let mut lib = Library::open_in_memory().unwrap();
    let mut x = vec![
        t("/m/zed/alpha/1.mp3", "1", Some("Zed"), Some("Alpha")),
        t("/m/zed/alpha/2.mp3", "2", Some("Zed"), Some("Alpha")),
        t("/m/va/alpha/3.mp3", "3", Some("Guest"), Some("Alpha")),
        t("/m/loose.mp3", "4", None, None),
        t("/m/100%_dir/5.mp3", "5", Some("Zed"), Some("Beta")),
    ];
    x[0].genre = Some("Rock".into());
    x[1].genre = Some("Rock".into());
    x[2].genre = Some("Jazz".into());
    x[2].album_artist = Some("Various".into());
    x[0].year = Some(2001);
    lib.upsert_tracks(&x).unwrap();
    assert_eq!(lib.track_count().unwrap(), 5);
    assert_eq!(
        lib.artists().unwrap(),
        [("Guest".to_string(), 1), ("Zed".to_string(), 3)]
    );
    assert_eq!(
        lib.genres().unwrap(),
        [("Jazz".to_string(), 1), ("Rock".to_string(), 2)]
    );
    assert_eq!(
        lib.albums().unwrap(),
        [
            AlbumRow {
                album: "Alpha".into(),
                artist: Some("Various".into()),
                year: None,
                tracks: 1
            },
            AlbumRow {
                album: "Alpha".into(),
                artist: Some("Zed".into()),
                year: Some(2001),
                tracks: 2
            },
            AlbumRow {
                album: "Beta".into(),
                artist: Some("Zed".into()),
                year: None,
                tracks: 1
            },
        ]
    );
    assert_eq!(
        lib.folders().unwrap(),
        [
            (PathBuf::from("/m"), 1),
            (PathBuf::from("/m/100%_dir"), 1),
            (PathBuf::from("/m/va/alpha"), 1),
            (PathBuf::from("/m/zed/alpha"), 2),
        ]
    );
    assert_eq!(lib.tracks_by_artist("Zed").unwrap().len(), 3);
    assert_eq!(lib.tracks_by_album("Alpha", Some("Zed")).unwrap().len(), 2);
    assert_eq!(
        lib.tracks_by_album("Alpha", Some("Various")).unwrap().len(),
        1
    );
    assert_eq!(lib.tracks_by_genre("Rock").unwrap().len(), 2);
    assert_eq!(lib.tracks_in_folder(Path::new("/m/zed")).unwrap().len(), 2);
    assert_eq!(lib.tracks_in_folder(Path::new("/m/zed/")).unwrap().len(), 2);
    assert_eq!(lib.tracks_in_folder(Path::new("/m/ze")).unwrap().len(), 0);
    assert_eq!(
        lib.tracks_in_folder(Path::new("/m/100%_dir"))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(lib.tracks_in_folder(Path::new("/m/100%")).unwrap().len(), 0);
    assert_eq!(lib.tracks_in_folder(Path::new("/m")).unwrap().len(), 5);
}

#[test]
fn favorites_toggle() {
    let mut lib = Library::open_in_memory().unwrap();
    let p = Path::new("/m/a.mp3");
    assert!(!lib.is_favorite(p).unwrap());
    // Unknown path is added on demand.
    assert!(lib.toggle_favorite(p).unwrap());
    assert!(lib.is_favorite(p).unwrap());
    assert_eq!(lib.track_count().unwrap(), 1);
    lib.set_favorite(p, true).unwrap(); // idempotent
    assert_eq!(lib.favorites().unwrap().len(), 1);
    assert!(!lib.toggle_favorite(p).unwrap());
    assert!(lib.favorites().unwrap().is_empty());
    lib.set_favorite(Path::new("/never/seen.mp3"), false)
        .unwrap();
}

#[test]
fn history_order_distinct_and_bounded() {
    let mut lib = Library::open_in_memory().unwrap();
    lib.set_history_limit(4);
    for p in ["/a.mp3", "/b.mp3", "/a.mp3", "/c.mp3", "/d.mp3", "/b.mp3"] {
        lib.record_play(Path::new(p)).unwrap();
    }
    assert_eq!(lib.history_len().unwrap(), 4);
    // Kept plays: a c d b -> distinct most recent first.
    assert_eq!(titles(&lib.recent(10).unwrap()), ["b", "d", "c", "a"]);
    assert_eq!(titles(&lib.recent(2).unwrap()), ["b", "d"]);
    lib.record_play(Path::new("/e.mp3")).unwrap();
    assert_eq!(titles(&lib.recent(10).unwrap()), ["e", "b", "d", "c"]);
}

#[test]
fn refresh_and_purge_missing() {
    let dir = tempfile::tempdir().unwrap();
    let keep = dir.path().join("keep.wav");
    let gone = dir.path().join("gone.wav");
    std::fs::copy(fixture("sine.wav"), &keep).unwrap();
    std::fs::copy(fixture("sine.wav"), &gone).unwrap();
    let mut lib = Library::open_in_memory().unwrap();
    lib.upsert_tracks(&[TrackInfo::from_path(&keep), TrackInfo::from_path(&gone)])
        .unwrap();
    lib.set_favorite(&gone, true).unwrap();
    lib.record_play(&gone).unwrap();
    let pl = lib.create_playlist("p").unwrap();
    lib.add_to_playlist(pl, &[gone.clone(), keep.clone()])
        .unwrap();

    assert_eq!(lib.refresh_missing().unwrap(), 0);
    std::fs::remove_file(&gone).unwrap();
    assert_eq!(lib.refresh_missing().unwrap(), 1);
    assert!(keep.exists());
    assert_eq!(lib.track_count().unwrap(), 1);
    assert_eq!(lib.search("gone", 10).unwrap().len(), 0);
    assert!(lib.favorites().unwrap().is_empty());
    assert!(lib.recent(10).unwrap().is_empty());
    // Playlist keeps the entry (index == position).
    assert_eq!(lib.playlist_tracks(pl).unwrap().len(), 2);

    // Re-scan clears the flag.
    std::fs::copy(fixture("sine.wav"), &gone).unwrap();
    assert_eq!(lib.refresh_missing().unwrap(), 0);
    assert_eq!(lib.track_count().unwrap(), 2);
    std::fs::remove_file(&gone).unwrap();
    lib.refresh_missing().unwrap();

    assert_eq!(lib.purge_missing().unwrap(), 1);
    assert_eq!(lib.history_len().unwrap(), 0);
    let items = lib.playlist_tracks(pl).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].path, keep);
    lib.remove_from_playlist(pl, 0).unwrap(); // positions renumbered from 0
    assert_eq!(lib.purge_missing().unwrap(), 0);
}

#[test]
fn playlists_crud_reorder_cascade() {
    let mut lib = Library::open_in_memory().unwrap();
    let id = lib.create_playlist("  Road Trip ").unwrap();
    assert!(lib.create_playlist("Road Trip").is_err());
    assert!(lib.create_playlist("   ").is_err());
    let other = lib.create_playlist("Another").unwrap();
    lib.rename_playlist(id, "Drive").unwrap();
    assert!(lib.rename_playlist(id, "Another").is_err());
    assert!(lib.rename_playlist(9999, "x").is_err());

    let flac = fixture("sine.flac");
    let wav = fixture("untagged file ü.wav");
    let mp3 = fixture("sine.mp3");
    assert_eq!(
        lib.add_to_playlist(id, &[flac.clone(), wav.clone(), mp3.clone()])
            .unwrap(),
        3
    );
    // Duplicates are allowed in playlists.
    lib.add_to_playlist(id, std::slice::from_ref(&flac))
        .unwrap();
    assert!(
        lib.add_to_playlist(9999, std::slice::from_ref(&flac))
            .is_err()
    );

    let items = lib.playlist_tracks(id).unwrap();
    // Unknown tracks were read with real metadata.
    assert_eq!(items[0].title, "Sine Test");
    assert_eq!(items[0].artist.as_deref(), Some("deroock"));
    assert_eq!(items[0].codec.as_deref(), Some("FLAC"));
    assert!(items[0].duration.is_some());
    assert_eq!(items[1].title, "untagged file ü");
    assert_eq!(lib.track_count().unwrap(), 3);

    let paths = |lib: &Library| {
        lib.playlist_tracks(id)
            .unwrap()
            .into_iter()
            .map(|t| t.path)
            .collect::<Vec<_>>()
    };
    lib.move_in_playlist(id, 0, 2).unwrap();
    assert_eq!(
        paths(&lib),
        [wav.clone(), mp3.clone(), flac.clone(), flac.clone()]
    );
    lib.move_in_playlist(id, 3, 0).unwrap();
    assert_eq!(
        paths(&lib),
        [flac.clone(), wav.clone(), mp3.clone(), flac.clone()]
    );
    assert!(lib.move_in_playlist(id, 0, 4).is_err());
    lib.remove_from_playlist(id, 1).unwrap();
    assert_eq!(paths(&lib), [flac.clone(), mp3.clone(), flac.clone()]);
    assert!(lib.remove_from_playlist(id, 3).is_err());

    let rows = lib.playlists().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].id, rows[0].tracks), (other, 0));
    assert_eq!((rows[1].name.as_str(), rows[1].tracks), ("Drive", 3));

    lib.delete_playlist(id).unwrap();
    assert_eq!(lib.playlists().unwrap().len(), 1);
    assert!(lib.playlist_tracks(id).unwrap().is_empty());
    assert_eq!(
        lib.track_count().unwrap(),
        3,
        "tracks survive playlist delete"
    );
}

#[test]
fn session_round_trip_and_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("lib.db");
    let mut lib = Library::open(&db).unwrap();
    assert_eq!(lib.load_session(), None);
    let s = Session {
        queue: vec![PathBuf::from("/m/a b.flac"), PathBuf::from("/m/日本語.mp3")],
        current: Some(1),
        position_ms: 61_500,
    };
    lib.save_session(&s).unwrap();
    assert_eq!(lib.load_session(), Some(s.clone()));
    let empty = Session::default();
    lib.save_session(&empty).unwrap();
    assert_eq!(lib.load_session(), Some(empty));
    lib.save_session(&s).unwrap();
    drop(lib);
    assert_eq!(Library::open(&db).unwrap().load_session(), Some(s));

    rusqlite::Connection::open(&db)
        .unwrap()
        .execute("UPDATE session SET value = 'queue = 7 [[['", [])
        .unwrap();
    assert_eq!(Library::open(&db).unwrap().load_session(), None);
}

// ---------- M3U ----------

#[test]
fn m3u_round_trip_relative_and_absolute() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let music = root.join("music/My Band/日本語 ø");
    std::fs::create_dir_all(&music).unwrap();
    std::fs::create_dir_all(root.join("lists")).unwrap();
    let a = music.join("01 first song.flac");
    let b = root.join("lists/#hash.mp3");
    let c = root.join("elsewhere ü.wav");
    for p in [&a, &b, &c] {
        std::fs::write(p, b"x").unwrap();
    }
    let mut ta = t(a.to_str().unwrap(), "First", Some("My Band"), None);
    ta.duration = Some(Duration::from_millis(61_600));
    let tracks = [ta, TrackInfo::from_path(&b), TrackInfo::from_path(&c)];

    for (name, relative) in [("rel.m3u8", true), ("abs.m3u", false)] {
        let pl = root.join("lists").join(name);
        write_m3u(&pl, &tracks, relative).unwrap();
        let text = std::fs::read_to_string(&pl).unwrap();
        assert!(
            text.starts_with("#EXTM3U\n#EXTINF:62,My Band - First\n"),
            "{text}"
        );
        assert!(text.contains("#EXTINF:-1,#hash\n"), "{text}");
        if relative {
            assert!(
                text.contains("\n../music/My Band/日本語 ø/01 first song.flac\n"),
                "{text}"
            );
            assert!(text.contains("\n./#hash.mp3\n"), "{text}");
        } else {
            assert!(text.contains(&format!("\n{}\n", a.display())), "{text}");
        }
        let got: Vec<PathBuf> = read_m3u(&pl)
            .unwrap()
            .into_iter()
            .map(|p| p.canonicalize().unwrap())
            .collect();
        assert_eq!(got, [a.clone(), b.clone(), c.clone()], "{name}");
    }
    // No temp files left behind.
    assert_eq!(std::fs::read_dir(root.join("lists")).unwrap().count(), 3);
}

#[test]
fn m3u_read_crlf_bom_urls_comments() {
    let dir = tempfile::tempdir().unwrap();
    let pl = dir.path().join("in.m3u8");
    let body = "\u{feff}#EXTM3U\r\n#EXTINF:10,Someone - Title\r\nsub/a b.mp3\r\n\r\n\
                # a comment\r\n  /abs/x.flac  \r\nhttp://radio.example/stream\r\n\
                HTTPS://x.example/y.mp3\r\nfile:///music/caf%C3%A9%20bar.mp3\r\n\
                file://localhost/music/z.ogg\r\nlast.wav";
    std::fs::write(&pl, body).unwrap();
    assert_eq!(
        read_m3u(&pl).unwrap(),
        [
            dir.path().join("sub/a b.mp3"),
            PathBuf::from("/abs/x.flac"),
            PathBuf::from("/music/café bar.mp3"),
            PathBuf::from("/music/z.ogg"),
            dir.path().join("last.wav"),
        ]
    );
}

#[test]
fn m3u_latin1_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let pl = dir.path().join("old.m3u");
    std::fs::write(&pl, b"#EXTM3U\n/music/caf\xe9 \xd8.mp3\n").unwrap();
    assert_eq!(read_m3u(&pl).unwrap(), [PathBuf::from("/music/café Ø.mp3")]);
    // UTF-8 .m3u stays UTF-8.
    std::fs::write(&pl, "/music/café.mp3\n").unwrap();
    assert_eq!(read_m3u(&pl).unwrap(), [PathBuf::from("/music/café.mp3")]);
}

#[test]
fn m3u_write_refuses_audio_target() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("song.MP3");
    std::fs::write(&target, b"audio").unwrap();
    assert!(write_m3u(&target, &[TrackInfo::from_path("/a.flac")], false).is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"audio");
    assert!(read_m3u(&dir.path().join("missing.m3u")).is_err());
}

#[test]
fn m3u_import_into_playlist() {
    let dir = tempfile::tempdir().unwrap();
    // Canonical: lexical `..` through a symlinked tempdir (macOS /var) would not resolve.
    let root = dir.path().canonicalize().unwrap();
    let pl = root.join("fixtures.m3u8");
    std::fs::write(
        &pl,
        format!(
            "#EXTM3U\n{}\n{}\n",
            fixture("sine.ogg").display(),
            fixture("sine_cover.mp3").display()
        ),
    )
    .unwrap();
    let mut lib = Library::open_in_memory().unwrap();
    let id = lib.create_playlist("Imported").unwrap();
    lib.add_to_playlist(id, &read_m3u(&pl).unwrap()).unwrap();
    let items = lib.playlist_tracks(id).unwrap();
    assert_eq!(items.len(), 2);
    assert!(items[1].has_cover);
    let out = root.join("export.m3u8");
    write_m3u(&out, &items, true).unwrap();
    assert_eq!(
        read_m3u(&out)
            .unwrap()
            .into_iter()
            .map(|p| p.canonicalize().unwrap())
            .collect::<Vec<_>>(),
        [
            fixture("sine.ogg").canonicalize().unwrap(),
            fixture("sine_cover.mp3").canonicalize().unwrap()
        ]
    );
}
