//! Tag/property reading via lofty (library-owned). Public API is the lead contract.

use std::path::Path;

use crate::types::TrackInfo;

/// Read tags and properties. Never fails: falls back to `TrackInfo::from_path`.
pub fn read_track(path: &Path) -> TrackInfo {
    TrackInfo::from_path(path)
}

/// Embedded front cover (or first picture) bytes, if any.
pub fn read_cover(path: &Path) -> Option<Vec<u8>> {
    let _ = path;
    None
}
