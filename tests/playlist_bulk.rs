//! Bulk add to playlist: duplicate detection, actions, modes, rollback, undo.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use roock::library::database::{AddPlan, DupAction, DupKind, DupMode, Library};
use roock::types::TrackInfo;

fn t(path: &str, title: &str, artist: Option<&str>, secs: Option<f64>) -> TrackInfo {
    TrackInfo {
        path: PathBuf::from(path),
        title: title.into(),
        artist: artist.map(Into::into),
        duration: secs.map(Duration::from_secs_f64),
        ..Default::default()
    }
}

/// Library with playlist "Mix" holding `items` (stored first so no file reads happen).
fn mix(items: &[TrackInfo]) -> (Library, i64) {
    let mut lib = Library::open_in_memory().unwrap();
    lib.upsert_tracks(items).unwrap();
    let id = lib.create_playlist("Mix").unwrap();
    let paths: Vec<PathBuf> = items.iter().map(|t| t.path.clone()).collect();
    lib.add_to_playlist(id, &paths).unwrap();
    (lib, id)
}

fn paths(lib: &Library, id: i64) -> Vec<String> {
    lib.playlist_tracks(id)
        .unwrap()
        .iter()
        .map(|t| t.path.display().to_string())
        .collect()
}

fn kinds(p: &AddPlan) -> Vec<(usize, DupKind, usize)> {
    p.dups
        .iter()
        .map(|d| (d.index, d.kind, d.position))
        .collect()
}

fn song() -> TrackInfo {
    t("/m/song.mp3", "Song", Some("Band"), Some(200.0))
}

#[test]
fn batch_dedupe_exact_and_possible_rules() {
    let (lib, id) = mix(&[song(), t("/m/other.mp3", "Other", Some("Band"), None)]);
    let plan = lib
        .plan_add(
            id,
            vec![
                t("/m/new.mp3", "New", None, None),
                song(),                                                    // exact
                t("/m/song.flac", "  song ", Some("BAND  "), Some(201.9)), // possible
                t("/m/far.flac", "Song", Some("Band"), Some(202.5)),       // > 2 s
                t("/m/untagged.flac", "Song", None, Some(200.0)),          // no artist
                t("/m/new.mp3", "New", None, None),                        // in-batch dup
                t("/m/other.ogg", "OTHER", Some("band"), Some(10.0)),      // unknown dur
            ],
        )
        .unwrap();
    assert_eq!(plan.tracks.len(), 6, "first occurrence kept");
    assert_eq!(plan.batch_dupes, 1);
    assert_eq!(
        kinds(&plan),
        [
            (1, DupKind::Exact, 0),
            (2, DupKind::Possible, 0),
            (5, DupKind::Possible, 1)
        ]
    );
    // Missing title also never matches.
    let plan = lib
        .plan_add(id, vec![t("/m/blank.mp3", " ", Some("Band"), Some(200.0))])
        .unwrap();
    assert!(plan.dups.is_empty());
}

/// No title tag: the title is the file stem.
fn untagged(path: &str, artist: &str) -> TrackInfo {
    let mut t = TrackInfo::from_path(path);
    t.artist = Some(artist.into());
    t.duration = Some(Duration::from_secs(2));
    t
}

#[test]
fn untagged_title_never_matches_but_tag_equal_to_stem_does() {
    // Untagged rips: "01" by Band on two albums must not match, through the DB on either side.
    let (lib, id) = mix(&[untagged("/m/A/01.flac", "Band")]);
    let plan = lib
        .plan_add(id, vec![untagged("/m/B/01.flac", "Band")])
        .unwrap();
    assert!(plan.dups.is_empty());
    let plan = lib
        .plan_add(id, vec![t("/m/B/01.flac", "01", Some("Band"), Some(2.0))])
        .unwrap();
    assert!(plan.dups.is_empty(), "tagged vs untagged");
    // A real tag equal to the file name matches (MP3 → FLAC upgrade), on either side.
    let (lib, id) = mix(&[t("/m/x/Song.mp3", "Song", Some("Band"), Some(2.0))]);
    let plan = lib
        .plan_add(
            id,
            vec![
                t("/m/y/Song.flac", "Song", Some("Band"), Some(2.0)),
                t("/m/y/02 song.flac", "Song", Some("Band"), Some(2.0)),
            ],
        )
        .unwrap();
    assert_eq!(
        kinds(&plan),
        [(0, DupKind::Possible, 0), (1, DupKind::Possible, 0)]
    );
}

/// Copy a fixture to `dir/name` and give it a title and artist tag.
fn tagged_copy(dir: &Path, fixture: &str, name: &str, title: &str) -> PathBuf {
    use lofty::prelude::*;
    use lofty::tag::Tag;
    let p = dir.join(name);
    std::fs::copy(Path::new("tests/fixtures").join(fixture), &p).unwrap();
    let mut tag = Tag::new(lofty::read_from_path(&p).unwrap().primary_tag_type());
    tag.set_title(title.into());
    tag.set_artist("Band".into());
    tag.save_to_path(&p, lofty::config::WriteOptions::default())
        .unwrap();
    p
}

#[test]
fn real_files_with_title_tag_equal_to_stem_match() {
    use roock::library::metadata::read_track;
    let dir = tempfile::tempdir().unwrap();
    for (a, b) in [
        (
            ("Yesterday.mp3", "Yesterday"),
            ("Yesterday.flac", "Yesterday"),
        ),
        // read_track trims, so "  song " becomes "song", the stem.
        (("song.mp3", "Song"), ("song.flac", "  song ")),
    ] {
        let old = read_track(&tagged_copy(dir.path(), "sine.mp3", a.0, a.1));
        let new = read_track(&tagged_copy(dir.path(), "sine.flac", b.0, b.1));
        assert!(!old.title_from_file && !new.title_from_file, "{a:?} {b:?}");
        let (lib, id) = mix(&[old]);
        let plan = lib.plan_add(id, vec![new]).unwrap();
        assert_eq!(kinds(&plan), [(0, DupKind::Possible, 0)], "{a:?} {b:?}");
    }
    // Same files without tags: title is the stem, never a possible duplicate.
    let raw = |f: &str, n: &str| {
        let p = dir.path().join(n);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::copy(Path::new("tests/fixtures").join(f), &p).unwrap();
        let mut t = read_track(&p);
        assert!(t.title_from_file, "{n}");
        t.artist = Some("Band".into());
        t
    };
    let (lib, id) = mix(&[raw("untagged file ü.wav", "a/Track.wav")]);
    let plan = lib
        .plan_add(id, vec![raw("untagged file ü.wav", "b/Track.wav")])
        .unwrap();
    assert!(plan.dups.is_empty());
}

#[cfg(unix)]
#[test]
fn exact_duplicate_through_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("a.wav");
    std::fs::write(&real, b"x").unwrap();
    let link = dir.path().join("link.wav");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let mut a = t("", "A", None, None);
    a.path = real;
    let mut b = a.clone();
    b.path = link.clone();
    let mut c = a.clone();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    c.path = dir.path().join("sub/../a.wav");
    let (lib, id) = mix(&[a]);
    let plan = lib.plan_add(id, vec![b.clone(), b, c]).unwrap();
    assert_eq!(plan.batch_dupes, 2);
    assert_eq!(kinds(&plan), [(0, DupKind::Exact, 0)]);
}

fn actions_setup() -> (Library, i64, AddPlan) {
    let (lib, id) = mix(&[
        t("/m/a.mp3", "A", Some("X"), None),
        t("/m/b.mp3", "B", Some("X"), Some(100.0)),
        t("/m/c.mp3", "C", Some("X"), None),
    ]);
    let plan = lib
        .plan_add(
            id,
            vec![
                t("/m/n.mp3", "N", None, None),
                t("/m/a.mp3", "A", Some("X"), None),
                t("/m/b.flac", "B", Some("X"), Some(101.0)),
            ],
        )
        .unwrap();
    assert_eq!(
        kinds(&plan),
        [(1, DupKind::Exact, 0), (2, DupKind::Possible, 1)]
    );
    (lib, id, plan)
}

#[test]
fn skip_all() {
    let (mut lib, id, plan) = actions_setup();
    let r = lib.apply_add(&plan, &[]).unwrap();
    assert_eq!((r.added, r.skipped, r.replaced), (1, 2, 0));
    assert_eq!(
        paths(&lib, id),
        ["/m/a.mp3", "/m/b.mp3", "/m/c.mp3", "/m/n.mp3"]
    );
}

#[test]
fn replace_moves_exact_and_swaps_possible_in_place() {
    let (mut lib, id, plan) = actions_setup();
    let r = lib
        .apply_add(&plan, &[DupAction::Replace, DupAction::Replace])
        .unwrap();
    assert_eq!((r.added, r.skipped, r.replaced), (1, 0, 2));
    assert_eq!(
        paths(&lib, id),
        ["/m/b.flac", "/m/c.mp3", "/m/n.mp3", "/m/a.mp3"]
    );
}

#[test]
fn keep_both_appends_possible_and_is_skip_for_exact() {
    let (mut lib, id, plan) = actions_setup();
    let r = lib
        .apply_add(&plan, &[DupAction::KeepBoth, DupAction::KeepBoth])
        .unwrap();
    assert_eq!((r.added, r.skipped, r.replaced), (2, 1, 0));
    assert_eq!(
        paths(&lib, id),
        ["/m/a.mp3", "/m/b.mp3", "/m/c.mp3", "/m/n.mp3", "/m/b.flac"]
    );
}

#[test]
fn config_modes() {
    assert_eq!(DupMode::parse(" Skip "), Some(DupMode::Skip));
    assert_eq!(DupMode::parse("REPLACE"), Some(DupMode::Replace));
    assert_eq!(DupMode::parse("ask"), Some(DupMode::Ask));
    assert_eq!(DupMode::parse("merge"), None);
    let (_, _, plan) = actions_setup();
    assert_eq!(DupMode::Ask.actions(&plan), None);
    assert_eq!(
        DupMode::Skip.actions(&plan),
        Some(vec![DupAction::Skip, DupAction::Skip])
    );
    // Replace mode never swaps a different file in automatically.
    assert_eq!(
        DupMode::Replace.actions(&plan),
        Some(vec![DupAction::Replace, DupAction::Skip])
    );
    let (lib, id) = mix(&[]);
    let clean = lib.plan_add(id, vec![song()]).unwrap();
    assert_eq!(DupMode::Ask.actions(&clean), Some(vec![]));
}

#[test]
fn whole_playlist_replace_and_undo() {
    let (mut lib, id) = mix(&[song(), t("/m/b.mp3", "B", None, None)]);
    let queue = [
        t("/m/q1.mp3", "Q1", None, None),
        t("/m/q2.mp3", "Q2", None, None),
        t("/m/q1.mp3", "Q1", None, None),
    ];
    lib.upsert_tracks(&queue).unwrap();
    let r = lib.replace_playlist(id, &queue).unwrap();
    assert_eq!((r.added, r.skipped, r.removed), (2, 1, 2));
    assert_eq!(paths(&lib, id), ["/m/q1.mp3", "/m/q2.mp3"]);
    lib.undo(&r.undo.unwrap()).unwrap();
    assert_eq!(paths(&lib, id), ["/m/song.mp3", "/m/b.mp3"]);
}

#[test]
fn failed_apply_rolls_back_everything() {
    let (mut lib, id) = mix(&[song()]);
    let tracks_before = lib.track_count().unwrap();
    // Stale plan: the playlist changed after the duplicate check.
    let plan = lib
        .plan_add(id, vec![t("/m/new.mp3", "New", None, None)])
        .unwrap();
    lib.remove_from_playlist(id, 0).unwrap();
    assert!(lib.apply_add(&plan, &[]).is_err());
    assert!(paths(&lib, id).is_empty());
    // Error after new tracks were stored inside the transaction (playlist gone, so the
    // item insert hits the foreign key): the stored tracks are rolled back too.
    let plan = lib
        .plan_add(id, vec![t("/m/new.mp3", "New", None, None)])
        .unwrap();
    lib.delete_playlist(id).unwrap();
    assert!(lib.apply_add(&plan, &[]).is_err());
    assert_eq!(lib.track_count().unwrap(), tracks_before);
}

#[test]
fn undo_restores_exact_order_once_and_refuses_after_other_edits() {
    let (mut lib, id, plan) = actions_setup();
    let r = lib
        .apply_add(&plan, &[DupAction::Replace, DupAction::Replace])
        .unwrap();
    let snap = r.undo.unwrap();
    lib.undo(&snap).unwrap();
    assert_eq!(paths(&lib, id), ["/m/a.mp3", "/m/b.mp3", "/m/c.mp3"]);
    // Snapshot no longer matches the playlist: second undo refused.
    assert!(lib.undo(&snap).is_err());

    let plan = lib
        .plan_add(id, vec![t("/m/z.mp3", "Z", None, None)])
        .unwrap();
    let snap = lib.apply_add(&plan, &[]).unwrap().undo.unwrap();
    lib.move_in_playlist(id, 0, 1).unwrap();
    assert!(lib.undo(&snap).is_err());
    assert_eq!(
        paths(&lib, id),
        ["/m/b.mp3", "/m/a.mp3", "/m/c.mp3", "/m/z.mp3"]
    );
}

#[test]
fn nothing_to_write_gives_no_undo() {
    let (mut lib, id) = mix(&[song()]);
    let plan = lib.plan_add(id, vec![song()]).unwrap();
    let r = lib.apply_add(&plan, &[]).unwrap();
    assert_eq!((r.added, r.skipped, r.undo), (0, 1, None));
}

#[test]
fn remove_duplicates_keeps_first() {
    let a = t("/m/a.mp3", "A", None, None);
    let b = t("/m/b.mp3", "B", None, None);
    let (mut lib, id) = mix(&[a.clone(), b.clone(), a.clone(), b, a]);
    assert_eq!(lib.duplicate_positions(id).unwrap(), [2, 3, 4]);
    let r = lib.remove_duplicates(id).unwrap();
    assert_eq!(r.removed, 3);
    assert_eq!(paths(&lib, id), ["/m/a.mp3", "/m/b.mp3"]);
    lib.undo(&r.undo.unwrap()).unwrap();
    assert_eq!(paths(&lib, id).len(), 5);
}

#[test]
fn perf_add_1000_to_1000_with_dedupe() {
    let mk = |i: usize| {
        t(
            &format!("/m/artist {}/{i:05}.flac", i % 50),
            &format!("Song {i}"),
            Some(&format!("Artist {}", i % 50)),
            Some(180.0 + (i % 90) as f64),
        )
    };
    let existing: Vec<TrackInfo> = (0..1000).map(mk).collect();
    let (mut lib, id) = mix(&existing);
    // Half overlap: 500 exact duplicates, 500 new.
    let batch: Vec<TrackInfo> = (500..1500).map(mk).collect();
    lib.upsert_tracks(&batch).unwrap();
    let t0 = Instant::now();
    let plan = lib.plan_add(id, batch).unwrap();
    let r = lib.apply_add(&plan, &[]).unwrap();
    let took = t0.elapsed();
    println!(
        "BENCH bulk add 1000 → 1000 with dedupe: {} ms",
        took.as_millis()
    );
    assert_eq!(plan.dups.len(), 500);
    assert_eq!((r.added, r.skipped), (500, 500));
    assert_eq!(paths(&lib, id).len(), 1500);
    let budget = if cfg!(debug_assertions) { 5 } else { 1 };
    assert!(took < Duration::from_secs(budget), "took {took:?}");
}

#[test]
fn files_only_need_to_exist_for_canonical_paths() {
    // Missing files fall back to the stored path, so they still match exactly.
    assert!(!Path::new("/m/song.mp3").exists());
    let (lib, id) = mix(&[song()]);
    let plan = lib.plan_add(id, vec![song()]).unwrap();
    assert_eq!(kinds(&plan), [(0, DupKind::Exact, 0)]);
}
