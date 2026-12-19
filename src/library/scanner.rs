//! Async file discovery. Public API is the stable interface.

use std::cmp::Ordering as CmpOrdering;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};

use walkdir::WalkDir;

use crate::types::is_audio_path;

#[derive(Debug, Clone, PartialEq)]
pub enum ScanEvent {
    Progress {
        visited: usize,
        found: usize,
    },
    /// Newly found audio files, in stable sorted order per directory.
    Batch(Vec<PathBuf>),
    /// Non-fatal problem (permission denied, symlink loop, missing path).
    Warning(String),
    Done {
        found: usize,
        cancelled: bool,
        /// Unsupported, hidden or unreadable entries passed over.
        skipped: usize,
    },
}

pub struct ScanHandle {
    pub events: Receiver<ScanEvent>,
    cancel: Arc<AtomicBool>,
}

impl ScanHandle {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

const BATCH: usize = 256;
const PROGRESS_EVERY: usize = 1024;
/// Bounded so a slow consumer applies backpressure instead of growing memory.
const CHANNEL_CAP: usize = 64;

/// Scan files and/or directories on a background thread. Files are accepted if
/// `is_audio_path`; directories are listed (one level) or walked when `recursive`.
pub fn scan(paths: Vec<PathBuf>, recursive: bool) -> ScanHandle {
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, events) = mpsc::sync_channel(CHANNEL_CAP);
    let fallback = tx.clone();
    let flag = Arc::clone(&cancel);
    let spawned = std::thread::Builder::new()
        .name("roock-scan".into())
        .spawn(move || {
            scan_blocking(&paths, recursive, &flag, &mut |ev| {
                // Receiver dropped: nobody listens, stop scanning.
                if tx.send(ev).is_err() {
                    flag.store(true, Ordering::Relaxed);
                }
            });
        });
    if let Err(e) = spawned {
        let _ = fallback.send(ScanEvent::Warning(format!("cannot start scanner: {e}")));
        let _ = fallback.send(ScanEvent::Done {
            found: 0,
            cancelled: false,
            skipped: 0,
        });
    }
    ScanHandle { events, cancel }
}

/// Synchronous core used by `scan` and tests.
pub fn scan_blocking(
    paths: &[PathBuf],
    recursive: bool,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(ScanEvent),
) {
    let mut s = Scanner {
        cancel,
        emit,
        // ponytail: dedupe set grows with found files (fine for ~10^5); spill to the M3 DB if needed.
        seen: HashSet::new(),
        batch: Vec::with_capacity(BATCH),
        visited: 0,
        found: 0,
        skipped: 0,
    };
    for path in paths {
        if s.cancelled() {
            break;
        }
        match std::fs::metadata(path) {
            Err(e) => s.warn(format!("{}: {e}", path.display())),
            Ok(m) if m.is_dir() => s.walk_dir(path, recursive),
            Ok(_) => {
                s.visit();
                if is_audio_path(path) {
                    s.accept(path.clone());
                } else {
                    s.warn(format!("{}: not a supported audio file", path.display()));
                }
            }
        }
    }
    s.flush();
    let (visited, found, cancelled, skipped) = (s.visited, s.found, s.cancelled(), s.skipped);
    (s.emit)(ScanEvent::Progress { visited, found });
    (s.emit)(ScanEvent::Done {
        found,
        cancelled,
        skipped,
    });
}

struct Scanner<'a> {
    cancel: &'a AtomicBool,
    emit: &'a mut dyn FnMut(ScanEvent),
    seen: HashSet<PathBuf>,
    batch: Vec<PathBuf>,
    visited: usize,
    found: usize,
    skipped: usize,
}

impl Scanner<'_> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn visit(&mut self) {
        self.visited += 1;
        if self.visited.is_multiple_of(PROGRESS_EVERY) {
            self.flush();
            (self.emit)(ScanEvent::Progress {
                visited: self.visited,
                found: self.found,
            });
        }
    }

    fn accept(&mut self, path: PathBuf) {
        let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if !self.seen.insert(key) {
            // Same file again (symlink, overlapping roots): counted like other in-batch dupes.
            self.skipped += 1;
            return;
        }
        self.found += 1;
        self.batch.push(path);
        if self.batch.len() >= BATCH {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if !self.batch.is_empty() {
            let batch = std::mem::replace(&mut self.batch, Vec::with_capacity(BATCH));
            (self.emit)(ScanEvent::Batch(batch));
        }
    }

    fn warn(&mut self, msg: String) {
        self.skipped += 1;
        tracing::warn!("scan: {msg}");
        (self.emit)(ScanEvent::Warning(msg));
    }

    fn walk_dir(&mut self, dir: &Path, recursive: bool) {
        // Files before subfolders, so each folder's tracks stay together.
        let mut walk = WalkDir::new(dir).follow_links(true).sort_by(|a, b| {
            let (da, db) = (a.file_type().is_dir(), b.file_type().is_dir());
            da.cmp(&db)
                .then_with(|| natural_cmp(a.file_name(), b.file_name()))
        });
        if !recursive {
            walk = walk.max_depth(1);
        }
        // The root was passed explicitly, so it is kept even if hidden.
        let hidden = std::cell::Cell::new(0);
        let entries = walk.into_iter().filter_entry(|e| {
            let keep = e.depth() == 0 || !e.is_hidden();
            hidden.set(hidden.get() + usize::from(!keep));
            keep
        });
        for item in entries {
            if self.cancelled() {
                return;
            }
            match item {
                Ok(e) => {
                    self.visit();
                    if e.depth() > 0 && e.file_type().is_file() {
                        if is_audio_path(e.path()) {
                            self.accept(e.into_path());
                        } else {
                            self.skipped += 1;
                        }
                    }
                }
                Err(err) => self.warn(describe(&err)),
            }
        }
        self.skipped += hidden.get();
    }
}

fn describe(err: &walkdir::Error) -> String {
    let path = err
        .path()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    match (err.loop_ancestor(), err.io_error()) {
        (Some(anc), _) => format!("{path}: symlink loop to {}, skipped", anc.display()),
        (None, Some(io)) => format!("{path}: {io}"),
        (None, None) => err.to_string(),
    }
}

/// Case-insensitive order with digit runs compared numerically ("2 x" < "10 x").
fn natural_cmp(a: &OsStr, b: &OsStr) -> CmpOrdering {
    let (a, b) = (a.to_string_lossy(), b.to_string_lossy());
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        let o = match (x.peek(), y.peek()) {
            (None, None) => return a.cmp(&b),
            (None, Some(_)) => return CmpOrdering::Less,
            (Some(_), None) => return CmpOrdering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let n = digits(&mut x);
                let m = digits(&mut y);
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                n.len().cmp(&m.len()).then_with(|| n.cmp(m))
            }
            (Some(&c), Some(&d)) => {
                x.next();
                y.next();
                c.to_lowercase().cmp(d.to_lowercase())
            }
        };
        if o != CmpOrdering::Equal {
            return o;
        }
    }
}

fn digits(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(c) = it.next_if(char::is_ascii_digit) {
        s.push(c);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::natural_cmp;
    use std::ffi::OsStr;

    #[test]
    fn natural_order() {
        let mut v = vec!["10 b.mp3", "2 a.mp3", "B.mp3", "a.mp3", "01 x.mp3", "Ä.mp3"];
        v.sort_by(|a, b| natural_cmp(OsStr::new(a), OsStr::new(b)));
        assert_eq!(
            v,
            ["01 x.mp3", "2 a.mp3", "10 b.mp3", "a.mp3", "B.mp3", "Ä.mp3"]
        );
    }
}
