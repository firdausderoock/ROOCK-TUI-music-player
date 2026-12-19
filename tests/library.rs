//! Library tests (T05 scanner, T09 metadata). Uses tests/fixtures (read-only).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use roock::library::metadata::{read_cover, read_track};
use roock::library::scanner::{ScanEvent, scan, scan_blocking};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

const READABLE: &[&str] = &[
    "sine.wav",
    "sine.flac",
    "sine.mp3",
    "sine.ogg",
    "sine.opus",
    "sine.aac",
    "sine.m4a",
    "sine.aiff",
    "sine_alac.m4a",
    "sine_cover.mp3",
    "untagged file ü.wav",
];

fn expected_codec(name: &str) -> &'static str {
    match name {
        "sine.wav" | "untagged file ü.wav" => "WAV",
        "sine.flac" => "FLAC",
        "sine.mp3" | "sine_cover.mp3" => "MP3",
        "sine.ogg" => "Vorbis",
        "sine.opus" => "Opus",
        "sine.aac" | "sine.m4a" => "AAC",
        "sine.aiff" => "AIFF",
        "sine_alac.m4a" => "ALAC",
        _ => unreachable!(),
    }
}

#[test]
fn metadata_per_format() {
    println!(
        "{:<20} {:<7} {:<10} {:<8} {:<15} {:>2} {:>5} {:<5} {:>6} {:>5} {:>3} {:>5} {:>2} {:<5}",
        "file",
        "codec",
        "title",
        "artist",
        "album",
        "tr",
        "year",
        "genre",
        "rate",
        "bits",
        "ch",
        "kbps",
        "s",
        "cover"
    );
    for name in READABLE {
        let t = read_track(&fixture(name));
        println!(
            "{:<20} {:<7} {:<10} {:<8} {:<15} {:>2} {:>5} {:<5} {:>6} {:>5} {:>3} {:>5} {:>2.1} {:<5}",
            name,
            t.codec.as_deref().unwrap_or("-"),
            t.title,
            t.artist.as_deref().unwrap_or("-"),
            t.album.as_deref().unwrap_or("-"),
            t.track_no.map_or("-".into(), |v| v.to_string()),
            t.year.map_or("-".into(), |v| v.to_string()),
            t.genre.as_deref().unwrap_or("-"),
            t.sample_rate.map_or("-".into(), |v| v.to_string()),
            t.bit_depth.map_or("-".into(), |v| v.to_string()),
            t.channels.map_or("-".into(), |v| v.to_string()),
            t.bitrate_kbps.map_or("-".into(), |v| v.to_string()),
            t.duration.map_or(0.0, |d| d.as_secs_f64()),
            t.has_cover,
        );

        assert_eq!(t.codec.as_deref(), Some(expected_codec(name)), "{name}");
        let d = t.duration.unwrap_or_else(|| panic!("{name}: no duration"));
        assert!(
            (d.as_secs_f64() - 2.0).abs() < 0.15,
            "{name}: duration {d:?}"
        );
        assert_eq!(t.channels, Some(2), "{name}");
        assert!(t.sample_rate.is_some_and(|r| r > 0), "{name}");
        assert!(t.size > 0, "{name}");
        let lossless = matches!(expected_codec(name), "WAV" | "FLAC" | "AIFF" | "ALAC");
        assert_eq!(
            t.bit_depth.is_some(),
            lossless,
            "{name}: bit_depth {:?}",
            t.bit_depth
        );

        // Containers differ in what they carry (AIFF: NAME only, ADTS: nothing):
        // any field present must match the fixture; nothing may be invented.
        let stem = Path::new(name).file_stem().unwrap().to_string_lossy();
        assert!(t.title == "Sine Test" || t.title == stem, "{name}");
        assert!(t.artist.as_deref().is_none_or(|v| v == "deroock"), "{name}");
        assert!(
            t.album.as_deref().is_none_or(|v| v == "ROOCK Fixtures"),
            "{name}"
        );
        assert!(t.track_no.is_none_or(|v| v == 1), "{name}");
        assert!(t.year.is_none_or(|v| v == 2026), "{name}");
        assert!(t.genre.as_deref().is_none_or(|v| v == "Test"), "{name}");
        if FULLY_TAGGED.contains(name) {
            assert_eq!(t.title, "Sine Test", "{name}");
            assert_eq!(t.artist.as_deref(), Some("deroock"), "{name}");
            assert_eq!(t.album.as_deref(), Some("ROOCK Fixtures"), "{name}");
            assert_eq!(t.track_no, Some(1), "{name}");
            assert_eq!(t.year, Some(2026), "{name}");
            assert_eq!(t.genre.as_deref(), Some("Test"), "{name}");
        }
    }
}

#[test]
fn partial_and_untagged_containers() {
    let aiff = read_track(&fixture("sine.aiff"));
    assert_eq!(aiff.title, "Sine Test"); // AIFF NAME chunk only
    assert_eq!(aiff.artist, None);
    let adts = read_track(&fixture("sine.aac"));
    assert_eq!(adts.title, "sine"); // ADTS carries no tags
    assert_eq!(adts.album, None);
}

/// Fixtures verified to carry the full tag set (see the printed table).
const FULLY_TAGGED: &[&str] = &[
    "sine.wav",
    "sine.flac",
    "sine.mp3",
    "sine.ogg",
    "sine.opus",
    "sine.m4a",
    "sine_alac.m4a",
    "sine_cover.mp3",
];

#[test]
fn untagged_falls_back_to_stem() {
    let t = read_track(&fixture("untagged file ü.wav"));
    assert_eq!(t.title, "untagged file ü");
    assert_eq!(t.artist, None);
    assert_eq!(t.album, None);
    assert_eq!(t.year, None);
    assert!(!t.has_cover);
}

#[test]
fn corrupt_and_missing_fall_back() {
    let p = fixture("corrupt.mp3");
    let t = read_track(&p);
    assert_eq!(t.title, "corrupt");
    assert_eq!(t.artist, None);
    assert_eq!(t.duration, None);
    assert_eq!(t.size, fs::metadata(&p).unwrap().len());
    assert_eq!(read_cover(&p), None);

    let missing = fixture("does-not-exist.flac");
    assert_eq!(read_track(&missing).title, "does-not-exist");
    assert_eq!(read_cover(&missing), None);
}

#[test]
fn cover_is_png() {
    let p = fixture("sine_cover.mp3");
    assert!(read_track(&p).has_cover);
    let cover = read_cover(&p).expect("cover");
    assert!(cover.starts_with(b"\x89PNG"), "not a PNG");
    assert_eq!(cover, fs::read(fixture("cover.png")).unwrap());
    assert_eq!(read_cover(&fixture("sine.mp3")), None);
    assert!(!read_track(&fixture("sine.mp3")).has_cover);
}

// ---------------------------------------------------------------- scanner

struct Run {
    files: Vec<PathBuf>,
    warnings: Vec<String>,
    done: Option<(usize, bool)>,
    progress: usize,
    skipped: usize,
}

fn run(paths: &[PathBuf], recursive: bool) -> Run {
    run_with(paths, recursive, &AtomicBool::new(false), |_, _| {})
}

fn run_with(
    paths: &[PathBuf],
    recursive: bool,
    cancel: &AtomicBool,
    mut hook: impl FnMut(&ScanEvent, &AtomicBool),
) -> Run {
    let mut r = Run {
        files: vec![],
        warnings: vec![],
        done: None,
        progress: 0,
        skipped: 0,
    };
    scan_blocking(paths, recursive, cancel, &mut |ev| {
        assert!(r.done.is_none(), "event after Done: {ev:?}");
        hook(&ev, cancel);
        match ev {
            ScanEvent::Batch(b) => {
                assert!(!b.is_empty());
                r.files.extend(b)
            }
            ScanEvent::Warning(w) => r.warnings.push(w),
            ScanEvent::Progress { .. } => r.progress += 1,
            ScanEvent::Done {
                found,
                cancelled,
                skipped,
            } => {
                r.done = Some((found, cancelled));
                r.skipped = skipped;
            }
        }
    });
    let (found, _) = r.done.expect("Done emitted");
    assert_eq!(found, r.files.len());
    r
}

#[test]
fn recursive_order_is_natural_folder_by_folder_and_counts_skipped() {
    let dir = tree();
    let r = run(&[dir.path().to_path_buf()], true);
    assert_eq!(
        names(&r.files, dir.path()),
        [
            "2 two.MP3",
            "10 ten.ogg",
            "Bjørk – Jóga.flac",
            "日本語 曲.mp3",
            "sub/deep a.wav",
            "sub/inner/deeper.m4a",
        ]
    );
    // notes.txt, cover.jpg, .hidden.mp3, .git, sub/.cache
    assert_eq!(r.skipped, 5);
}

fn names(files: &[PathBuf], root: &Path) -> Vec<String> {
    files
        .iter()
        .map(|p| p.strip_prefix(root).unwrap().to_string_lossy().into_owned())
        .collect()
}

fn touch(p: &Path) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, b"").unwrap();
}

fn tree() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    for f in [
        "Bjørk – Jóga.flac",
        "日本語 曲.mp3",
        "10 ten.ogg",
        "2 two.MP3",
        "notes.txt",
        "cover.jpg",
        ".hidden.mp3",
        "sub/deep a.wav",
        "sub/inner/deeper.m4a",
        ".git/x.mp3",
        "sub/.cache/y.flac",
    ] {
        touch(&r.join(f));
    }
    dir
}

#[test]
fn non_recursive_lists_one_level_sorted() {
    let dir = tree();
    let r = run(&[dir.path().to_path_buf()], false);
    assert_eq!(
        names(&r.files, dir.path()),
        [
            "2 two.MP3",
            "10 ten.ogg",
            "Bjørk – Jóga.flac",
            "日本語 曲.mp3"
        ]
    );
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(r.done, Some((4, false)));
    assert!(r.progress >= 1);
}

#[test]
fn recursive_walks_and_skips_hidden() {
    let dir = tree();
    let r = run(&[dir.path().to_path_buf()], true);
    let mut got = names(&r.files, dir.path());
    got.sort();
    let mut want = vec![
        "2 two.MP3",
        "10 ten.ogg",
        "Bjørk – Jóga.flac",
        "日本語 曲.mp3",
        "sub/deep a.wav",
        "sub/inner/deeper.m4a",
    ];
    want.sort();
    assert_eq!(got, want);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
}

#[test]
fn explicit_files_hidden_ok_non_audio_warns_missing_warns_dedup() {
    let dir = tree();
    let r = dir.path();
    let paths = vec![
        r.join(".hidden.mp3"),
        r.join("notes.txt"),
        r.join("nope.flac"),
        r.join("2 two.MP3"),
        r.join("sub/../2 two.MP3"),
        r.join(".git"), // explicitly passed hidden dir is scanned
    ];
    let run = run(&paths, false);
    assert_eq!(
        names(&run.files, r),
        [".hidden.mp3", "2 two.MP3", ".git/x.mp3"]
    );
    assert_eq!(run.warnings.len(), 2, "{:?}", run.warnings);
    assert!(run.warnings[0].contains("notes.txt"));
    assert!(run.warnings[1].contains("nope.flac"));
}

#[test]
fn real_fixtures_dir() {
    let r = run(&[fixture("")], false);
    let got = names(&r.files, &fixture(""));
    assert!(got.contains(&"untagged file ü.wav".to_string()));
    assert!(
        !got.iter()
            .any(|n| n.ends_with(".wv") || n.ends_with(".png"))
    );
    assert_eq!(got.len(), 12); // 11 readable + corrupt.mp3
}

#[cfg(unix)]
#[test]
fn symlink_loop_terminates_with_warning() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    touch(&r.join("a/song.mp3"));
    std::os::unix::fs::symlink(r, r.join("a/loop")).unwrap();
    // A second link to a real dir: its files are deduplicated by canonical path.
    std::os::unix::fs::symlink(r.join("a"), r.join("alias")).unwrap();
    let run = run(&[r.to_path_buf()], true);
    assert_eq!(names(&run.files, r), ["a/song.mp3"]);
    assert!(
        run.warnings.iter().any(|w| w.contains("loop")),
        "{:?}",
        run.warnings
    );
    assert_eq!(run.done, Some((1, false)));
}

#[cfg(unix)]
#[test]
fn symlinked_file_in_same_folder_counts_as_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    for n in ["a", "b", "c", "d", "song"] {
        touch(&r.join(format!("{n}.mp3")));
    }
    std::os::unix::fs::symlink(r.join("song.mp3"), r.join("link_song.mp3")).unwrap();
    let run = run(&[r.to_path_buf()], false);
    assert_eq!(run.files.len(), 5);
    assert_eq!(
        run.skipped, 1,
        "same file via symlink is a skipped duplicate"
    );
}

#[cfg(unix)]
#[test]
fn permission_denied_warns_and_continues() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let r = dir.path();
    touch(&r.join("a/locked/secret.mp3"));
    touch(&r.join("b/open.mp3"));
    let locked = r.join("a/locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
        }
    }
    let _restore = Restore(locked.clone());
    if fs::read_dir(&locked).is_ok() {
        eprintln!("skipped: running with root-like privileges");
        return;
    }
    let run = run(&[r.to_path_buf()], true);
    assert_eq!(names(&run.files, r), ["b/open.mp3"]);
    assert!(
        run.warnings.iter().any(|w| w.contains("locked")),
        "{:?}",
        run.warnings
    );
    assert_eq!(run.done, Some((1, false)));
}

fn big_dir(n: usize) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for i in 0..n {
        fs::write(dir.path().join(format!("track {i:05}.mp3")), b"").unwrap();
    }
    dir
}

#[test]
fn large_directory_complete_and_batched() {
    let dir = big_dir(5000);
    let mut batches = 0;
    let r = run_with(
        &[dir.path().to_path_buf()],
        false,
        &AtomicBool::new(false),
        |ev, _| {
            if let ScanEvent::Batch(b) = ev {
                assert!(b.len() <= 256);
                batches += 1;
            }
        },
    );
    assert_eq!(r.files.len(), 5000);
    assert_eq!(r.done, Some((5000, false)));
    assert!(batches >= 5000 / 256);
    assert!(
        r.progress >= 2 && r.progress < 50,
        "progress {}",
        r.progress
    );
    let n = names(&r.files, dir.path());
    assert!(n.windows(2).all(|w| w[0] < w[1]), "sorted");
}

#[test]
fn cancel_stops_early() {
    let dir = big_dir(2000);
    let r = run_with(
        &[dir.path().to_path_buf()],
        false,
        &AtomicBool::new(false),
        |ev, c| {
            if matches!(ev, ScanEvent::Batch(_)) {
                c.store(true, Ordering::Relaxed);
            }
        },
    );
    let (found, cancelled) = r.done.unwrap();
    assert!(cancelled);
    assert!(found < 2000, "found {found}");

    let pre = AtomicBool::new(true);
    let r = run_with(&[dir.path().to_path_buf()], false, &pre, |_, _| {});
    assert_eq!(r.done, Some((0, true)));
}

#[test]
fn async_scan_delivers_done() {
    let dir = tree();
    let h = scan(vec![dir.path().to_path_buf()], true);
    let mut files = 0;
    loop {
        match h
            .events
            .recv_timeout(Duration::from_secs(10))
            .expect("event")
        {
            ScanEvent::Batch(b) => files += b.len(),
            ScanEvent::Done {
                found, cancelled, ..
            } => {
                assert_eq!((found, cancelled), (6, false));
                break;
            }
            _ => {}
        }
    }
    assert_eq!(files, 6);
}

#[test]
fn async_scan_cancel_and_drop() {
    let dir = big_dir(3000);
    let h = scan(vec![dir.path().to_path_buf()], false);
    h.cancel();
    let done = h
        .events
        .iter()
        .find_map(|e| match e {
            ScanEvent::Done {
                found, cancelled, ..
            } => Some((found, cancelled)),
            _ => None,
        })
        .expect("Done");
    assert!(done.1 || done.0 == 3000);

    // Dropping the receiver must not hang or panic the scan thread.
    drop(scan(vec![dir.path().to_path_buf()], false));
}
