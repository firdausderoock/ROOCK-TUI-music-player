//! Async file discovery (library-owned). Public API is the lead contract.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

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

/// Scan files and/or directories on a background thread. Files are accepted if
/// `is_audio_path`; directories are listed (one level) or walked when `recursive`.
pub fn scan(paths: Vec<PathBuf>, recursive: bool) -> ScanHandle {
    let _ = (paths, recursive);
    todo!("library agent")
}

/// Synchronous core used by `scan` and tests.
pub fn scan_blocking(
    paths: &[PathBuf],
    recursive: bool,
    cancel: &AtomicBool,
    emit: &mut dyn FnMut(ScanEvent),
) {
    let _ = (paths, recursive, cancel, emit);
    todo!("library agent")
}
