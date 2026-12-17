//! Library panel: views, search, favorites, playlists (tui-owned). Public API is the lead contract.
//!
//! Keys reach `handle_key` only while the library panel has focus. Return `Unhandled` for keys the
//! panel doesn't use so global shortcuts (space, n/p, +/-, ...) still work; while the search box or a
//! name prompt is active, consume every key (typing must never trigger playback shortcuts).

use std::path::PathBuf;

use crossterm::event::KeyEvent;
use ratatui::Frame;
use ratatui::layout::Rect;

use crate::library::database::Library;
use crate::types::TrackInfo;
use crate::ui::theme::Theme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LibraryView {
    #[default]
    AllTracks,
    Albums,
    Artists,
    Genres,
    Folders,
    Favorites,
    Recent,
    Playlists,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LibOutcome {
    /// Key consumed, nothing for the app to do.
    None,
    /// Key not used by the panel: the app applies the global key map.
    Unhandled,
    /// Replace the queue with `tracks` and play `tracks[start]`.
    Play {
        tracks: Vec<TrackInfo>,
        start: usize,
    },
    /// Append to the queue.
    Enqueue(Vec<TrackInfo>),
    /// Import an M3U/M3U8 file into the queue (app scans the paths).
    ImportPaths(Vec<PathBuf>),
    /// One-line message for the status bar.
    Status(String),
}

#[derive(Clone, Debug, Default)]
pub struct LibraryBrowser {
    pub view: LibraryView,
    /// Set by `refresh`/navigation; tracks listed in the current (sub)view.
    pub tracks: Vec<TrackInfo>,
    pub cursor: usize,
    /// Some while the search box is open; results replace `tracks`.
    pub search: Option<String>,
    /// Last DB error, shown in the panel.
    pub error: Option<String>,
}

impl LibraryBrowser {
    /// Reload the current view from the database (called by the app after imports).
    pub fn refresh(&mut self, db: &Library) {
        let _ = db;
    }

    /// `queue` = current play queue (for "save queue as playlist" / export).
    pub fn handle_key(
        &mut self,
        key: &KeyEvent,
        db: &mut Library,
        queue: &[TrackInfo],
    ) -> LibOutcome {
        let _ = (key, db, queue);
        LibOutcome::Unhandled
    }
}

pub fn render(frame: &mut Frame, area: Rect, lib: &LibraryBrowser, theme: &Theme, focused: bool) {
    let _ = (frame, area, lib, theme, focused);
}
