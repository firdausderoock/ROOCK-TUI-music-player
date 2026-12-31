//! Library panel: views, search, favorites, playlists. Public API is the stable interface.
//!
//! Keys reach `handle_key` only while the library panel has focus. Return `Unhandled` for keys the
//! panel doesn't use so global shortcuts (space, n/p, +/-, ...) still work; while the search box or a
//! name prompt is active, consume every key (typing must never trigger playback shortcuts).
//!
//! Navigation is three levels: views (All tracks, Albums, ...) › groups (an album, an artist, a
//! playlist, ...) › tracks. Views without groups (All tracks, Favorites, Recent) open straight to
//! their tracks.
//!
//! Key map (panel focused, not typing):
//! - `↑ k` `↓ j` `PgUp` `PgDn` `Home g` `End G`: move. `Enter` (`→ l` on views/groups): open.
//! - `Esc` `Backspace` (`← h` below the top level): back. At the top level `Esc`/`Backspace` do
//!   nothing; `← h` fall through to seek.
//! - Track lists (incl. search results): `Enter` play list from cursor, `a` enqueue track, `A`
//!   enqueue all listed, `e`/`E` play the marked tracks (or the cursor track) next (inside a
//!   playlist only `E`: `e` is Export there), `p` add track to a playlist (picker prompt), `s`
//!   sort (All tracks only).
//! - Playlists list: `n` new, `r` rename, `x`/`Del` delete (y/n confirm), `w` save queue as
//!   playlist, `e` export selected to M3U8, `i` import M3U/M3U8 into the queue.
//! - Inside a playlist: `D`/`Del` remove item, `K`/`J` move item up/down, `w`, `e`, `i` as above.
//! - `/` opens search. Typing goes to the query (results update live), `Backspace` edits, `Enter`
//!   keeps the results and leaves typing (empty query closes), `Esc` closes search.
//! - Every prompt consumes all keys; `Enter` submits, `Esc` cancels.
//!
//! Everything else (space, `n`/`p` outside the noted contexts, `+`/`-`, `m`, `v`, `f`, `t`, `c`,
//! `b`, `Tab`, `?`, `q`, ...) returns `Unhandled`.

use std::collections::HashSet;
use std::path::PathBuf;

use anyhow::{Result, bail};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::library::database::{
    AddPlan, AddReport, DupAction, DupKind, DupMode, Library, PlaylistRow, Snapshot, SortKey,
};
use crate::library::playlist;
use crate::types::TrackInfo;
use crate::ui::theme::Theme;
use crate::ui::widgets::{fit, fit_left, fmt_dur, put, width};

/// Max search results shown.
pub const SEARCH_LIMIT: usize = 500;
/// Tracks shown in the Recent view.
pub const RECENT_LIMIT: usize = 100;
/// Adds larger than this ask y/n first.
pub const CONFIRM_OVER: usize = 200;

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

pub const VIEWS: [LibraryView; 8] = [
    LibraryView::AllTracks,
    LibraryView::Albums,
    LibraryView::Artists,
    LibraryView::Genres,
    LibraryView::Folders,
    LibraryView::Favorites,
    LibraryView::Recent,
    LibraryView::Playlists,
];

impl LibraryView {
    pub fn label(self) -> &'static str {
        match self {
            LibraryView::AllTracks => "All tracks",
            LibraryView::Albums => "Albums",
            LibraryView::Artists => "Artists",
            LibraryView::Genres => "Genres",
            LibraryView::Folders => "Folders",
            LibraryView::Favorites => "Favorites",
            LibraryView::Recent => "Recent",
            LibraryView::Playlists => "Playlists",
        }
    }

    /// Views that list groups before tracks.
    pub fn has_groups(self) -> bool {
        matches!(
            self,
            LibraryView::Albums
                | LibraryView::Artists
                | LibraryView::Genres
                | LibraryView::Folders
                | LibraryView::Playlists
        )
    }

    fn index(self) -> usize {
        VIEWS.iter().position(|v| *v == self).unwrap_or(0)
    }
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
    /// Insert after the current track.
    PlayNext(Vec<TrackInfo>),
    /// Import an M3U/M3U8 file into the queue (app scans the paths).
    ImportPaths(Vec<PathBuf>),
    /// One-line message for the status bar.
    Status(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Views,
    Groups,
    Tracks,
}

#[derive(Clone, Debug, PartialEq)]
enum Group {
    Album {
        name: String,
        artist: Option<String>,
    },
    Artist(String),
    Genre(String),
    Folder(PathBuf),
    Playlist {
        id: i64,
        name: String,
    },
}

impl Group {
    fn name(&self) -> String {
        match self {
            Group::Album { name, .. } | Group::Artist(name) | Group::Genre(name) => name.clone(),
            Group::Folder(p) => p.display().to_string(),
            Group::Playlist { name, .. } => name.clone(),
        }
    }
}

#[derive(Clone, Debug)]
struct GroupRow {
    group: Group,
    label: String,
    count: usize,
}

#[derive(Clone, Debug)]
enum PromptKind {
    NewPlaylist,
    Rename(i64),
    Delete(i64, String),
    SaveQueue,
    Export(i64),
    Import,
    /// Tracks to add, playlists to pick from, files already skipped by the caller.
    AddTo(Vec<TrackInfo>, Vec<PlaylistRow>, usize),
    /// Large batch: y/n before writing.
    ConfirmAdd(Box<AddPlan>, String),
    Dups(Box<DupReview>),
    /// `w` named an existing playlist: append / replace / cancel.
    SaveExisting(i64, String),
    ReplaceAll(i64, String),
    RemoveDups(i64, String, usize),
}

/// Duplicate prompt state. `actions[i]` belongs to `plan.dups[i]`.
#[derive(Clone, Debug)]
struct DupReview {
    plan: AddPlan,
    name: String,
    actions: Vec<DupAction>,
    review: bool,
    cursor: usize,
}

#[derive(Clone, Debug)]
struct Prompt {
    kind: PromptKind,
    input: String,
}

impl Prompt {
    /// Label for a line `w` cells wide (only the duplicate header adapts to `w`).
    fn label(&self, w: usize) -> String {
        match &self.kind {
            PromptKind::NewPlaylist => "New playlist name: ".into(),
            PromptKind::Rename(_) => "Rename to: ".into(),
            PromptKind::Delete(_, name) => format!("Delete playlist '{name}'? (y/n) "),
            PromptKind::SaveQueue => "Save queue as playlist: ".into(),
            PromptKind::Export(_) => "Export M3U8 to: ".into(),
            PromptKind::Import => "Import M3U/M3U8 from: ".into(),
            PromptKind::AddTo(t, ..) if t.len() == 1 => "Add to playlist # or new name: ".into(),
            PromptKind::AddTo(t, ..) => format!("Add {} tracks to # or new name: ", t.len()),
            PromptKind::ConfirmAdd(plan, name) => {
                format!("Add {} tracks to '{name}'? (y/n) ", plan.tracks.len())
            }
            PromptKind::Dups(d) => {
                let exact = d.plan.dups.iter().filter(|x| x.kind == DupKind::Exact);
                let exact = exact.count();
                dup_header(&d.name, exact, d.plan.dups.len() - exact, w)
            }
            PromptKind::SaveExisting(_, name) => {
                format!("'{name}' exists: a append · r replace · Esc cancel ")
            }
            PromptKind::ReplaceAll(_, name) => {
                format!("Replace every track in '{name}' with the queue? (y/n) ")
            }
            PromptKind::RemoveDups(_, name, n) => {
                format!("Remove {n} duplicate(s) from '{name}'? (y/n) ")
            }
        }
    }

    /// Prompts that take typed text (the rest are single-key choices).
    fn typed(&self) -> bool {
        matches!(
            self.kind,
            PromptKind::NewPlaylist
                | PromptKind::Rename(_)
                | PromptKind::SaveQueue
                | PromptKind::Export(_)
                | PromptKind::Import
                | PromptKind::AddTo(..)
        )
    }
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
    /// All-tracks sort order.
    pub sort: SortKey,
    level: Level,
    groups: Vec<GroupRow>,
    group: Option<Group>,
    /// Cursor in the group list while a group's tracks are shown.
    group_cursor: usize,
    /// Per-view counts for the top level (index = `VIEWS`).
    counts: [usize; 8],
    favs: HashSet<PathBuf>,
    /// Query whose results are in `tracks`.
    results_for: Option<String>,
    /// Query confirmed with Enter; typing mode = `search != confirmed`.
    confirmed: Option<String>,
    /// Cursor before the search opened, restored on close.
    saved_cursor: Option<usize>,
    prompt: Option<Prompt>,
    /// `playlist_duplicates` config, set by the app.
    pub dup_mode: DupMode,
    /// Marked tracks of the current list (cleared when the list changes).
    marks: HashSet<PathBuf>,
    /// Last playlist change made by the add flow or remove-duplicates, for `u`.
    undo: Option<(Snapshot, String)>,
}

/// Printable char of a key, ignoring Ctrl/Alt chords.
fn printable(key: &KeyEvent) -> Option<char> {
    match key.code {
        KeyCode::Char(c)
            if !key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            Some(c)
        }
        _ => None,
    }
}

impl LibraryBrowser {
    pub fn level(&self) -> Level {
        self.level
    }

    /// Search box open and accepting text.
    pub fn is_typing(&self) -> bool {
        self.search.is_some() && self.confirmed != self.search
    }

    /// A prompt (name, path, confirm, picker) is open.
    pub fn is_prompting(&self) -> bool {
        self.prompt.is_some()
    }

    /// Top level with no search or prompt (the sidebar grid can stand in for the list).
    pub fn at_views(&self) -> bool {
        self.level == Level::Views && self.search.is_none() && self.prompt.is_none()
    }

    /// e.g. `LIBRARY › Albums › ROOCK Fixtures`.
    pub fn breadcrumb(&self) -> String {
        let mut s = String::from("LIBRARY");
        if self.search.is_some() {
            s.push_str(" › Search");
            return s;
        }
        if self.level != Level::Views {
            s.push_str(" › ");
            s.push_str(self.view.label());
        }
        if let (Level::Tracks, Some(g)) = (self.level, &self.group) {
            s.push_str(" › ");
            s.push_str(&g.name());
        }
        s
    }

    /// Reload the current view from the database (called by the app after imports).
    pub fn refresh(&mut self, db: &Library) {
        let r = self.reload(db);
        self.error = r.err().map(|e| format!("{e:#}"));
        self.clamp();
    }

    fn reload(&mut self, db: &Library) -> Result<()> {
        if let (Some(q), Some(_)) = (&self.search, &self.results_for) {
            self.tracks = db.search(q, SEARCH_LIMIT)?;
            self.results_for = Some(q.clone());
            return self.load_favs(db);
        }
        match self.level {
            Level::Views => {
                self.counts = [
                    db.track_count()?,
                    db.albums()?.len(),
                    db.artists()?.len(),
                    db.genres()?.len(),
                    db.folders()?.len(),
                    db.favorites()?.len(),
                    db.recent(RECENT_LIMIT)?.len(),
                    db.playlists()?.len(),
                ];
            }
            Level::Groups => self.groups = load_groups(self.view, db)?,
            Level::Tracks => {
                self.tracks = self.load_tracks(db)?;
                self.load_favs(db)?;
            }
        }
        Ok(())
    }

    fn load_favs(&mut self, db: &Library) -> Result<()> {
        self.favs = db.favorites()?.into_iter().map(|t| t.path).collect();
        Ok(())
    }

    fn load_tracks(&self, db: &Library) -> Result<Vec<TrackInfo>> {
        Ok(match (self.view, &self.group) {
            (LibraryView::AllTracks, _) => db.all_tracks(self.sort)?,
            (LibraryView::Favorites, _) => db.favorites()?,
            (LibraryView::Recent, _) => db.recent(RECENT_LIMIT)?,
            (_, Some(Group::Album { name, artist })) => {
                db.tracks_by_album(name, artist.as_deref())?
            }
            (_, Some(Group::Artist(a))) => db.tracks_by_artist(a)?,
            (_, Some(Group::Genre(g))) => db.tracks_by_genre(g)?,
            (_, Some(Group::Folder(p))) => db.tracks_in_folder(p)?,
            (_, Some(Group::Playlist { id, .. })) => db.playlist_tracks(*id)?,
            (_, None) => Vec::new(),
        })
    }

    fn len(&self) -> usize {
        if self.search.is_some() {
            return self.tracks.len();
        }
        match self.level {
            Level::Views => VIEWS.len(),
            Level::Groups => self.groups.len(),
            Level::Tracks => self.tracks.len(),
        }
    }

    fn clamp(&mut self) {
        if self.level == Level::Views && self.search.is_none() {
            self.cursor = self.view.index();
        } else {
            self.cursor = self.cursor.min(self.len().saturating_sub(1));
        }
    }

    fn set_cursor(&mut self, c: usize) {
        self.cursor = c.min(self.len().saturating_sub(1));
        if self.level == Level::Views && self.search.is_none() {
            self.view = VIEWS[self.cursor];
        }
    }

    fn playlist_id(&self) -> Option<i64> {
        match (self.level, &self.group) {
            (Level::Tracks, Some(Group::Playlist { id, .. })) => Some(*id),
            (Level::Groups, _) if self.view == LibraryView::Playlists => {
                match self.groups.get(self.cursor).map(|g| &g.group) {
                    Some(Group::Playlist { id, .. }) => Some(*id),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn open_prompt(&mut self, kind: PromptKind, input: String) -> LibOutcome {
        self.prompt = Some(Prompt { kind, input });
        LibOutcome::None
    }

    /// `queue` = current play queue (for "save queue as playlist" / export).
    pub fn handle_key(
        &mut self,
        key: &KeyEvent,
        db: &mut Library,
        queue: &[TrackInfo],
    ) -> LibOutcome {
        let list = self.list_id();
        let out = self.dispatch(key, db, queue);
        if self.list_id() != list {
            self.marks.clear();
        }
        out
    }

    /// Identity of the listed tracks; marks only make sense within one list.
    fn list_id(&self) -> (LibraryView, Level, Option<String>, Option<String>) {
        let group = self.group.as_ref().map(Group::name);
        (self.view, self.level, group, self.results_for.clone())
    }

    /// Number of marked tracks in the current list.
    pub fn marked(&self) -> usize {
        self.marks.len()
    }

    fn dispatch(&mut self, key: &KeyEvent, db: &mut Library, queue: &[TrackInfo]) -> LibOutcome {
        if key.kind == KeyEventKind::Release {
            return LibOutcome::None;
        }
        if self.prompt.is_some() {
            return self.prompt_key(key, db, queue);
        }
        if self.is_typing() {
            return self.search_key(key, db);
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let len = self.len();
        let nav = match key.code {
            _ if ctrl => None,
            KeyCode::Up | KeyCode::Char('k') => Some(self.cursor.saturating_sub(1)),
            KeyCode::Down | KeyCode::Char('j') => Some(self.cursor + 1),
            KeyCode::PageUp => Some(self.cursor.saturating_sub(10)),
            KeyCode::PageDown => Some(self.cursor + 10),
            KeyCode::Home | KeyCode::Char('g') => Some(0),
            KeyCode::End | KeyCode::Char('G') => Some(len.saturating_sub(1)),
            _ => None,
        };
        if let Some(c) = nav {
            self.set_cursor(c);
            return LibOutcome::None;
        }
        if ctrl || key.modifiers.contains(KeyModifiers::ALT) {
            return LibOutcome::Unhandled;
        }
        if key.code == KeyCode::Char('/') {
            self.confirmed = None;
            if self.search.is_none() {
                self.search = Some(String::new());
            }
            return LibOutcome::None;
        }
        if key.code == KeyCode::Char('u') {
            return self.undo(db);
        }
        if self.search.is_some() {
            return match key.code {
                KeyCode::Esc => {
                    self.close_search(db);
                    LibOutcome::None
                }
                KeyCode::Backspace => {
                    self.confirmed = None;
                    LibOutcome::None
                }
                _ => self.track_key(key, db).unwrap_or(LibOutcome::Unhandled),
            };
        }
        match self.level {
            Level::Views => self.views_key(key, db),
            Level::Groups => self.groups_key(key, db, queue),
            Level::Tracks => self.tracks_key(key, db, queue),
        }
    }

    fn close_search(&mut self, db: &Library) {
        self.search = None;
        self.confirmed = None;
        self.results_for = None;
        if let Some(c) = self.saved_cursor.take() {
            self.cursor = c;
        }
        self.refresh(db);
    }

    fn search_key(&mut self, key: &KeyEvent, db: &Library) -> LibOutcome {
        let q = self.search.get_or_insert_default();
        let changed = match key.code {
            KeyCode::Esc => {
                self.close_search(db);
                return LibOutcome::None;
            }
            KeyCode::Enter if q.trim().is_empty() => {
                self.close_search(db);
                return LibOutcome::None;
            }
            KeyCode::Enter => {
                self.confirmed = self.search.clone();
                // Results for the final query even if a keystroke's query failed.
                self.results_for.is_none()
            }
            KeyCode::Backspace => q.pop().is_some(),
            KeyCode::Up => {
                self.set_cursor(self.cursor.saturating_sub(1));
                false
            }
            KeyCode::Down => {
                self.set_cursor(self.cursor + 1);
                false
            }
            _ => match printable(key) {
                Some(c) => {
                    q.push(c);
                    true
                }
                None => false,
            },
        };
        if changed {
            if self.results_for.is_none() && self.saved_cursor.is_none() {
                self.saved_cursor = Some(self.cursor);
            }
            let q = self.search.clone().unwrap_or_default();
            match db.search(&q, SEARCH_LIMIT) {
                Ok(t) => {
                    self.tracks = t;
                    self.results_for = Some(q);
                    self.cursor = 0;
                    self.error = self.load_favs(db).err().map(|e| format!("{e:#}"));
                }
                Err(e) => self.error = Some(format!("{e:#}")),
            }
        }
        LibOutcome::None
    }

    fn views_key(&mut self, key: &KeyEvent, db: &Library) -> LibOutcome {
        match key.code {
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                self.view = VIEWS[self.cursor.min(VIEWS.len() - 1)];
                self.level = if self.view.has_groups() {
                    Level::Groups
                } else {
                    Level::Tracks
                };
                self.group = None;
                self.cursor = 0;
                self.refresh(db);
                LibOutcome::None
            }
            KeyCode::Esc | KeyCode::Backspace => LibOutcome::None,
            _ => LibOutcome::Unhandled,
        }
    }

    fn back(&mut self, db: &Library) -> LibOutcome {
        if self.level == Level::Tracks && self.view.has_groups() {
            self.level = Level::Groups;
            self.group = None;
            self.cursor = self.group_cursor;
        } else {
            self.level = Level::Views;
            self.group = None;
        }
        self.refresh(db);
        LibOutcome::None
    }

    fn groups_key(&mut self, key: &KeyEvent, db: &mut Library, queue: &[TrackInfo]) -> LibOutcome {
        let playlists = self.view == LibraryView::Playlists;
        match key.code {
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                if let Some(g) = self.groups.get(self.cursor) {
                    self.group = Some(g.group.clone());
                    self.group_cursor = self.cursor;
                    self.level = Level::Tracks;
                    self.cursor = 0;
                    self.refresh(db);
                }
                LibOutcome::None
            }
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h') => self.back(db),
            KeyCode::Char('n') if playlists => {
                self.open_prompt(PromptKind::NewPlaylist, String::new())
            }
            KeyCode::Char('r') if playlists => match self.groups.get(self.cursor) {
                Some(GroupRow {
                    group: Group::Playlist { id, name },
                    ..
                }) => {
                    let (id, name) = (*id, name.clone());
                    self.open_prompt(PromptKind::Rename(id), name)
                }
                _ => LibOutcome::None,
            },
            KeyCode::Char('x') | KeyCode::Delete if playlists => {
                match self.groups.get(self.cursor) {
                    Some(GroupRow {
                        group: Group::Playlist { id, name },
                        ..
                    }) => {
                        let kind = PromptKind::Delete(*id, name.clone());
                        self.open_prompt(kind, String::new())
                    }
                    _ => LibOutcome::None,
                }
            }
            _ if playlists => self.playlist_common(key, db, queue),
            _ => LibOutcome::Unhandled,
        }
    }

    /// Name of the playlist `playlist_id` points at.
    fn playlist_name(&self) -> String {
        match (&self.group, self.groups.get(self.cursor)) {
            (Some(Group::Playlist { name, .. }), _) if self.level == Level::Tracks => name.clone(),
            (_, Some(g)) => g.group.name(),
            _ => "playlist".into(),
        }
    }

    /// `w` save queue, `e` export, `i` import, `U` remove duplicates (playlists list and
    /// inside a playlist).
    fn playlist_common(&mut self, key: &KeyEvent, db: &Library, queue: &[TrackInfo]) -> LibOutcome {
        match key.code {
            KeyCode::Char('w') if queue.is_empty() => LibOutcome::Status("Queue is empty".into()),
            KeyCode::Char('w') => self.open_prompt(PromptKind::SaveQueue, String::new()),
            KeyCode::Char('U') => match self.playlist_id() {
                Some(id) => {
                    let name = self.playlist_name();
                    match db.duplicate_positions(id) {
                        Ok(d) if d.is_empty() => {
                            LibOutcome::Status(format!("No duplicates in '{name}'"))
                        }
                        Ok(d) => self
                            .open_prompt(PromptKind::RemoveDups(id, name, d.len()), String::new()),
                        Err(e) => LibOutcome::Status(format!("Error: {e:#}")),
                    }
                }
                None => LibOutcome::None,
            },
            KeyCode::Char('e') => match self.playlist_id() {
                Some(id) => {
                    let path = default_export_path(&self.playlist_name());
                    self.open_prompt(PromptKind::Export(id), path.display().to_string())
                }
                None => LibOutcome::None,
            },
            KeyCode::Char('i') => {
                let mut dir = music_dir().display().to_string();
                if !dir.ends_with(std::path::MAIN_SEPARATOR) {
                    dir.push(std::path::MAIN_SEPARATOR);
                }
                self.open_prompt(PromptKind::Import, dir)
            }
            _ => LibOutcome::Unhandled,
        }
    }

    /// Keys shared by every track list (incl. search results).
    fn track_key(&mut self, key: &KeyEvent, db: &Library) -> Option<LibOutcome> {
        let sel = self.tracks.get(self.cursor).cloned();
        Some(match key.code {
            KeyCode::Enter => match sel {
                Some(_) => LibOutcome::Play {
                    tracks: self.tracks.clone(),
                    start: self.cursor,
                },
                None => LibOutcome::None,
            },
            KeyCode::Char('a') => sel.map_or(LibOutcome::None, |t| LibOutcome::Enqueue(vec![t])),
            KeyCode::Char('A') if !self.tracks.is_empty() => {
                LibOutcome::Enqueue(self.tracks.clone())
            }
            KeyCode::Char('A') => LibOutcome::None,
            // Inside a playlist `e` is Export; `E` plays next everywhere.
            KeyCode::Char('e') if self.playlist_id().is_some() && self.search.is_none() => {
                return None;
            }
            KeyCode::Char('e' | 'E') => {
                let marked = self.marked_tracks();
                self.marks.clear();
                match (marked.is_empty(), sel) {
                    (false, _) => LibOutcome::PlayNext(marked),
                    (true, Some(t)) => LibOutcome::PlayNext(vec![t]),
                    (true, None) => LibOutcome::None,
                }
            }
            KeyCode::Char('p') => {
                let marked = self.marked_tracks();
                match (marked.is_empty(), sel) {
                    (false, _) => self.begin_add(marked, 0, db),
                    (true, Some(t)) => self.begin_add(vec![t], 0, db),
                    (true, None) => LibOutcome::None,
                }
            }
            KeyCode::Char('P') if !self.tracks.is_empty() => {
                self.begin_add(self.tracks.clone(), 0, db)
            }
            KeyCode::Char('P') => LibOutcome::None,
            KeyCode::Char('c') | KeyCode::Insert => {
                if let Some(t) = sel {
                    if !self.marks.remove(&t.path) {
                        self.marks.insert(t.path);
                    }
                    self.set_cursor(self.cursor + 1);
                }
                LibOutcome::None
            }
            _ => return None,
        })
    }

    /// Marked tracks in on-screen order.
    fn marked_tracks(&self) -> Vec<TrackInfo> {
        self.tracks
            .iter()
            .filter(|t| self.marks.contains(&t.path))
            .cloned()
            .collect()
    }

    /// Open the playlist picker for `tracks` (in add order). `skipped` = files the caller
    /// already passed over, reported in the final status.
    pub fn begin_add(
        &mut self,
        tracks: Vec<TrackInfo>,
        skipped: usize,
        db: &Library,
    ) -> LibOutcome {
        if tracks.is_empty() {
            return LibOutcome::Status(format!("No tracks to add · {skipped} skipped"));
        }
        match db.playlists() {
            Ok(rows) => self.open_prompt(PromptKind::AddTo(tracks, rows, skipped), String::new()),
            Err(e) => LibOutcome::Status(format!("Error: {e:#}")),
        }
    }

    /// Plan an add, then confirm (large batches) and resolve duplicates before writing.
    /// `id` None = new playlist `name`, created only when the add is applied.
    fn plan_add(
        &mut self,
        db: &mut Library,
        id: Option<i64>,
        name: String,
        tracks: Vec<TrackInfo>,
        skipped: usize,
    ) -> Result<LibOutcome> {
        let mut plan = match id {
            Some(id) => db.plan_add(id, tracks)?,
            None => db.plan_new(&name, tracks)?,
        };
        plan.skipped = skipped;
        if plan.tracks.len() > CONFIRM_OVER {
            return Ok(
                self.open_prompt(PromptKind::ConfirmAdd(Box::new(plan), name), String::new())
            );
        }
        self.resolve(db, plan, name)
    }

    fn resolve(&mut self, db: &mut Library, plan: AddPlan, name: String) -> Result<LibOutcome> {
        match self.dup_mode.actions(&plan) {
            Some(actions) => self.apply(db, &plan, &actions, name),
            None => {
                let review = DupReview {
                    actions: vec![DupAction::Skip; plan.dups.len()],
                    plan,
                    name,
                    review: false,
                    cursor: 0,
                };
                Ok(self.open_prompt(PromptKind::Dups(Box::new(review)), String::new()))
            }
        }
    }

    fn apply(
        &mut self,
        db: &mut Library,
        plan: &AddPlan,
        actions: &[DupAction],
        name: String,
    ) -> Result<LibOutcome> {
        let r = db.apply_add(plan, actions)?;
        self.marks.clear();
        Ok(self.finish(r, name))
    }

    /// Status line for a finished change; remembers it for `u`.
    fn finish(&mut self, r: AddReport, name: String) -> LibOutcome {
        // An identical list means every count was a no-op (e.g. exact dups moved to the end in
        // the same order), so printing them would contradict "no change".
        let Some(snap) = r.undo else {
            return LibOutcome::Status(format!("already in '{name}' · no change"));
        };
        let mut s = format!("✓ '{name}'");
        if r.added > 0 || r.removed == 0 {
            s.push_str(&format!(" · +{} added", r.added));
        }
        if r.removed > 0 {
            s.push_str(&format!(" · −{} removed", r.removed));
        }
        if r.skipped > 0 {
            s.push_str(&format!(" · {} skipped", r.skipped));
        }
        if r.replaced > 0 {
            s.push_str(&format!(" · {} replaced", r.replaced));
        }
        self.undo = Some((snap, name));
        s.push_str(" · u undo");
        LibOutcome::Status(s)
    }

    fn undo(&mut self, db: &mut Library) -> LibOutcome {
        let Some((snap, name)) = self.undo.take() else {
            return LibOutcome::Status("Nothing to undo".into());
        };
        let r = db.undo(&snap);
        self.refresh(db);
        match r {
            Ok(()) => LibOutcome::Status(format!("Undone: '{name}' restored")),
            Err(e) => LibOutcome::Status(format!("Cannot undo: {e:#}")),
        }
    }

    fn tracks_key(&mut self, key: &KeyEvent, db: &mut Library, queue: &[TrackInfo]) -> LibOutcome {
        if let Some(o) = self.track_key(key, db) {
            return o;
        }
        let pl = self.playlist_id();
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h') => self.back(db),
            KeyCode::Char('s') if self.view == LibraryView::AllTracks => {
                self.sort = match self.sort {
                    SortKey::Title => SortKey::Artist,
                    SortKey::Artist => SortKey::Album,
                    SortKey::Album => SortKey::Added,
                    SortKey::Added => SortKey::Duration,
                    SortKey::Duration => SortKey::Path,
                    SortKey::Path => SortKey::Title,
                };
                self.cursor = 0;
                self.refresh(db);
                LibOutcome::Status(format!("Sort: {:?}", self.sort))
            }
            KeyCode::Char('D') | KeyCode::Delete if pl.is_some() => {
                let id = pl.unwrap_or_default();
                if self.tracks.is_empty() {
                    return LibOutcome::None;
                }
                let r = db.remove_from_playlist(id, self.cursor);
                self.refresh(db);
                match r {
                    Ok(()) => LibOutcome::None,
                    Err(e) => LibOutcome::Status(format!("Remove failed: {e:#}")),
                }
            }
            KeyCode::Char(c @ ('K' | 'J')) if pl.is_some() => {
                let id = pl.unwrap_or_default();
                let from = self.cursor;
                let to = if c == 'K' {
                    from.saturating_sub(1)
                } else {
                    from + 1
                };
                if self.tracks.is_empty() || to == from || to >= self.tracks.len() {
                    return LibOutcome::None;
                }
                let r = db.move_in_playlist(id, from, to);
                if r.is_ok() {
                    self.cursor = to;
                }
                self.refresh(db);
                match r {
                    Ok(()) => LibOutcome::None,
                    Err(e) => LibOutcome::Status(format!("Move failed: {e:#}")),
                }
            }
            _ if pl.is_some() => self.playlist_common(key, db, queue),
            _ => LibOutcome::Unhandled,
        }
    }

    fn prompt_key(&mut self, key: &KeyEvent, db: &mut Library, queue: &[TrackInfo]) -> LibOutcome {
        let Some(p) = self.prompt.as_ref() else {
            return LibOutcome::None;
        };
        if !p.typed() {
            let r = self.choice_key(key, db, queue);
            self.refresh(db);
            return r.unwrap_or_else(|e| LibOutcome::Status(format!("Error: {e:#}")));
        }
        let Some(p) = self.prompt.as_mut() else {
            return LibOutcome::None;
        };
        match key.code {
            KeyCode::Esc => {
                self.prompt = None;
                LibOutcome::None
            }
            KeyCode::Backspace => {
                p.input.pop();
                LibOutcome::None
            }
            KeyCode::Enter => {
                let Some(p) = self.prompt.take() else {
                    return LibOutcome::None;
                };
                let out = self.submit(p, db, queue);
                self.refresh(db);
                out
            }
            _ => {
                if let Some(c) = printable(key) {
                    p.input.push(c);
                }
                LibOutcome::None
            }
        }
    }

    /// Single-key prompts (y/n confirms, append/replace, duplicates). Every key is consumed.
    fn choice_key(
        &mut self,
        key: &KeyEvent,
        db: &mut Library,
        queue: &[TrackInfo],
    ) -> Result<LibOutcome> {
        let Some(p) = self.prompt.take() else {
            return Ok(LibOutcome::None);
        };
        let c = printable(key).map(|c| c.to_ascii_lowercase());
        let esc = key.code == KeyCode::Esc;
        let yes = c == Some('y');
        let no = esc || c == Some('n');
        match p.kind {
            PromptKind::Delete(id, name) if yes => {
                db.delete_playlist(id)?;
                if self.undo.as_ref().is_some_and(|(s, _)| s.playlist == id) {
                    self.undo = None;
                }
                Ok(LibOutcome::Status(format!("Deleted playlist '{name}'")))
            }
            PromptKind::ConfirmAdd(plan, name) if yes => self.resolve(db, *plan, name),
            PromptKind::ReplaceAll(id, name) if yes => {
                let r = db.replace_playlist(id, queue)?;
                Ok(self.finish(r, name))
            }
            PromptKind::RemoveDups(id, name, _) if yes => {
                let r = db.remove_duplicates(id)?;
                Ok(self.finish(r, name))
            }
            PromptKind::Delete(..)
            | PromptKind::ConfirmAdd(..)
            | PromptKind::ReplaceAll(..)
            | PromptKind::RemoveDups(..)
                if no =>
            {
                Ok(LibOutcome::None)
            }
            PromptKind::SaveExisting(id, name) if c == Some('a') => {
                self.plan_add(db, Some(id), name, queue.to_vec(), 0)
            }
            PromptKind::SaveExisting(id, name) if c == Some('r') => {
                Ok(self.open_prompt(PromptKind::ReplaceAll(id, name), String::new()))
            }
            PromptKind::SaveExisting(..) if esc || c == Some('c') => Ok(LibOutcome::None),
            PromptKind::Dups(d) => self.dups_key(key, db, d),
            kind => {
                self.prompt = Some(Prompt {
                    kind,
                    input: p.input,
                });
                Ok(LibOutcome::None)
            }
        }
    }

    /// Duplicate prompt: Enter/s skip all, r replace all, e review each, Esc cancel. In review:
    /// ↑↓ move, s skip, r replace, b keep both (similar only), Enter apply.
    fn dups_key(
        &mut self,
        key: &KeyEvent,
        db: &mut Library,
        mut d: Box<DupReview>,
    ) -> Result<LibOutcome> {
        let n = d.plan.dups.len();
        let c = printable(key).map(|c| c.to_ascii_lowercase());
        match (key.code, c) {
            (KeyCode::Esc, _) => return Ok(LibOutcome::Status("Add cancelled · no change".into())),
            (KeyCode::Up, _) | (_, Some('k')) => d.cursor = d.cursor.saturating_sub(1),
            (KeyCode::Down, _) | (_, Some('j')) => d.cursor = (d.cursor + 1).min(n - 1),
            (KeyCode::PageUp, _) => d.cursor = d.cursor.saturating_sub(10),
            (KeyCode::PageDown, _) => d.cursor = (d.cursor + 10).min(n - 1),
            (KeyCode::Enter, _) if d.review => {
                return self.apply(db, &d.plan, &d.actions, d.name);
            }
            (KeyCode::Enter, _) | (_, Some('s')) if !d.review => {
                return self.apply(db, &d.plan, &[], d.name);
            }
            (_, Some('r')) if !d.review => {
                return self.apply(db, &d.plan, &vec![DupAction::Replace; n], d.name);
            }
            (_, Some('e')) if !d.review => d.review = true,
            (_, Some('s')) => d.actions[d.cursor] = DupAction::Skip,
            (_, Some('r')) => d.actions[d.cursor] = DupAction::Replace,
            (_, Some('b')) if d.plan.dups[d.cursor].kind == DupKind::Possible => {
                d.actions[d.cursor] = DupAction::KeepBoth;
            }
            _ => {}
        }
        self.prompt = Some(Prompt {
            kind: PromptKind::Dups(d),
            input: String::new(),
        });
        Ok(LibOutcome::None)
    }

    fn submit(&mut self, p: Prompt, db: &mut Library, queue: &[TrackInfo]) -> LibOutcome {
        let input = p.input.trim().to_owned();
        let r: Result<LibOutcome> = (|| {
            Ok(match p.kind {
                PromptKind::NewPlaylist => {
                    db.create_playlist(&input)?;
                    LibOutcome::Status(format!("Created playlist '{input}'"))
                }
                PromptKind::Rename(id) => {
                    db.rename_playlist(id, &input)?;
                    LibOutcome::Status(format!("Renamed playlist to '{input}'"))
                }
                PromptKind::SaveQueue => {
                    let rows = db.playlists()?;
                    match find_playlist(&rows, &input) {
                        Some(r) => self.open_prompt(
                            PromptKind::SaveExisting(r.id, r.name.clone()),
                            String::new(),
                        ),
                        None => self.plan_add(db, None, input, queue.to_vec(), 0)?,
                    }
                }
                PromptKind::Export(id) => {
                    let path = expand_tilde(&input);
                    let ext_ok = path.extension().is_some_and(|e| {
                        e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8")
                    });
                    if !ext_ok {
                        bail!("export path must end in .m3u8 or .m3u");
                    }
                    let tracks = db.playlist_tracks(id)?;
                    playlist::write_m3u(&path, &tracks, false)?;
                    LibOutcome::Status(format!(
                        "Exported {} track(s) to {}",
                        tracks.len(),
                        path.display()
                    ))
                }
                PromptKind::Import => {
                    let path = expand_tilde(&input);
                    let paths = playlist::read_m3u(&path)?;
                    if paths.is_empty() {
                        LibOutcome::Status(format!("No entries in {}", path.display()))
                    } else {
                        LibOutcome::ImportPaths(paths)
                    }
                }
                PromptKind::AddTo(tracks, rows, skipped) => {
                    let picked = input
                        .parse::<usize>()
                        .ok()
                        .and_then(|n| n.checked_sub(1))
                        .and_then(|i| rows.get(i))
                        .or_else(|| find_playlist(&rows, &input));
                    let (id, name) = match picked {
                        Some(r) => (Some(r.id), r.name.clone()),
                        None if input.parse::<usize>().is_ok() => {
                            bail!("no playlist #{input}")
                        }
                        None => (None, input.clone()),
                    };
                    self.plan_add(db, id, name, tracks, skipped)?
                }
                PromptKind::Delete(..)
                | PromptKind::ConfirmAdd(..)
                | PromptKind::Dups(..)
                | PromptKind::SaveExisting(..)
                | PromptKind::ReplaceAll(..)
                | PromptKind::RemoveDups(..) => LibOutcome::None,
            })
        })();
        r.unwrap_or_else(|e| LibOutcome::Status(format!("Error: {e:#}")))
    }
}

fn find_playlist<'a>(rows: &'a [PlaylistRow], name: &str) -> Option<&'a PlaylistRow> {
    rows.iter()
        .find(|r| r.name.eq_ignore_ascii_case(name.trim()))
}

fn load_groups(view: LibraryView, db: &Library) -> Result<Vec<GroupRow>> {
    let named = |rows: Vec<(String, usize)>, f: fn(String) -> Group| {
        rows.into_iter()
            .map(|(n, count)| GroupRow {
                label: n.clone(),
                group: f(n),
                count,
            })
            .collect()
    };
    Ok(match view {
        LibraryView::Albums => db
            .albums()?
            .into_iter()
            .map(|a| {
                let mut label = a.album.clone();
                if let Some(ar) = &a.artist {
                    label.push_str(&format!(" — {ar}"));
                }
                if let Some(y) = a.year {
                    label.push_str(&format!(" ({y})"));
                }
                GroupRow {
                    label,
                    count: a.tracks,
                    group: Group::Album {
                        name: a.album,
                        artist: a.artist,
                    },
                }
            })
            .collect(),
        LibraryView::Artists => named(db.artists()?, Group::Artist),
        LibraryView::Genres => named(db.genres()?, Group::Genre),
        LibraryView::Folders => db
            .folders()?
            .into_iter()
            .map(|(p, count)| GroupRow {
                label: p.display().to_string(),
                group: Group::Folder(p),
                count,
            })
            .collect(),
        LibraryView::Playlists => db
            .playlists()?
            .into_iter()
            .map(|p| GroupRow {
                label: p.name.clone(),
                count: p.tracks,
                group: Group::Playlist {
                    id: p.id,
                    name: p.name,
                },
            })
            .collect(),
        _ => Vec::new(),
    })
}

/// `~/Music` when it exists, else the home dir, else `.`.
fn music_dir() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let music = home.join("Music");
    if music.is_dir() { music } else { home }
}

/// `<music dir>/<name>.m3u8` with path separators and other unsafe chars replaced.
pub fn default_export_path(name: &str) -> PathBuf {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let safe = safe.trim().trim_start_matches('.');
    let safe = if safe.is_empty() { "playlist" } else { safe };
    music_dir().join(format!("{safe}.m3u8"))
}

/// Expand a leading `~` to the home dir.
pub fn expand_tilde(s: &str) -> PathBuf {
    let home = std::env::home_dir();
    match (s.strip_prefix('~'), home) {
        (Some(""), Some(h)) => h,
        (Some(rest), Some(h)) if rest.starts_with(['/', '\\']) => h.join(&rest[1..]),
        _ => PathBuf::from(s),
    }
}

/// `left` truncated and padded so `right` ends at cell `w`.
fn row(left: &str, right: &str, w: usize) -> String {
    let room = w.saturating_sub(width(right) + 1);
    let l = fit(left, room);
    let pad = w.saturating_sub(width(&l) + width(right));
    format!("{l}{}{right}", " ".repeat(pad))
}

/// Fit `s` to exactly `w` cells.
fn cell(s: &str, w: usize) -> String {
    let s = fit(s, w);
    let pad = w.saturating_sub(width(&s));
    format!("{s}{}", " ".repeat(pad))
}

fn track_row(t: &TrackInfo, fav: bool, marked: bool, w: usize) -> String {
    let mark = match (marked, fav) {
        (true, _) => "✓ ",
        (false, true) => "♥ ",
        (false, false) => "  ",
    };
    let dur = format!("{:>5}", t.duration.map(fmt_dur).unwrap_or_default());
    let room = w.saturating_sub(2 + width(&dur) + 1);
    let artist = t.artist.as_deref().unwrap_or("");
    let album = t.album.as_deref().unwrap_or("");
    let cols = if room >= 60 {
        let tw = room * 45 / 100;
        let aw = room * 25 / 100;
        format!(
            "{} {} {}",
            cell(&t.title, tw - 1),
            cell(artist, aw - 1),
            cell(album, room - tw - aw)
        )
    } else if room >= 30 {
        let tw = room * 60 / 100;
        format!("{} {}", cell(&t.title, tw - 1), cell(artist, room - tw))
    } else {
        cell(&t.title, room)
    };
    format!("{mark}{cols} {dur}")
}

/// Duplicate prompt header in `w` cells. Widest wording first; the name is cut before
/// the counts, so both counts stay readable in the ~37-column panel at 80x24.
fn dup_header(name: &str, exact: usize, similar: usize, w: usize) -> String {
    let variants = [
        (
            "Duplicates in '",
            format!("': {exact} same file · {similar} similar"),
        ),
        ("Dups in '", format!("': {exact} same · {similar} similar")),
        ("'", format!("': {exact} same · {similar} sim")),
    ];
    for (i, (pre, post)) in variants.iter().enumerate() {
        let room = w.saturating_sub(width(pre) + width(post));
        // A cut name is fine while it keeps a few readable cells; the last variant
        // takes any cut down to "…".
        let min = if i == variants.len() - 1 { 1 } else { 8 };
        if room >= width(name) || room >= min {
            return format!("{pre}{}{post}", fit(name, room));
        }
    }
    format!("{exact} same · {similar} sim")
}

/// Duplicate prompt body: key hints, then one row per duplicate (title · artist, kind,
/// existing position, chosen action in review), scrolled to keep the cursor visible.
fn dup_lines(d: &DupReview, w: usize, h: usize, theme: &Theme) -> Vec<Line<'static>> {
    // Widest first; the last fits the ~37-column panel at 80x24 so Esc is never cut.
    let hints: [&str; 3] = if d.review {
        [
            "↑↓ move · s skip · r replace · b keep both · Enter apply · Esc cancel",
            "s skip · r repl · b both · ⏎ apply · Esc",
            "s skip · r repl · b both · ⏎ ok · Esc",
        ]
    } else {
        [
            "Enter skip all · r replace all · e review each · Esc cancel",
            "⏎ skip all · r replace all · e review · Esc",
            "⏎ skip · r repl · e review · Esc",
        ]
    };
    let hint = hints.iter().find(|h| width(h) <= w).unwrap_or(&hints[2]);
    let mut lines = vec![Line::styled(fit(hint, w), theme.fg(theme.dim))];
    let room = h.saturating_sub(1);
    if room == 0 {
        return lines;
    }
    let off = d.cursor.saturating_sub(room - 1);
    for (i, dup) in d.plan.dups.iter().enumerate().skip(off).take(room) {
        let t = &d.plan.tracks[dup.index];
        let kind = match dup.kind {
            DupKind::Exact => "same file",
            DupKind::Possible => "similar",
        };
        let mut right = format!("{kind} #{}", dup.position + 1);
        if d.review {
            right.push_str(match d.actions.get(i) {
                Some(DupAction::Replace) => " · replace",
                Some(DupAction::KeepBoth) => " · keep both",
                _ => " · skip",
            });
        }
        let left = format!("{} · {}", t.title, t.artist.as_deref().unwrap_or("?"));
        let style = if i == d.cursor {
            theme.highlight()
        } else {
            theme.fg(theme.fg)
        };
        lines.push(Line::styled(row(&left, &right, w), style));
    }
    lines
}

fn empty_text(lib: &LibraryBrowser) -> &'static str {
    if lib.search.is_some() {
        return if lib.results_for.is_some() {
            "No matches"
        } else {
            "Type to search title, artist, album, genre, path…"
        };
    }
    match (lib.level, lib.view) {
        (Level::Groups, LibraryView::Playlists) => {
            "No playlists — press n to create one or w to save the queue"
        }
        (Level::Groups, _) => "Nothing here yet — press O to add music",
        (Level::Tracks, LibraryView::Favorites) => "No favorites yet — press B on a playing track",
        (Level::Tracks, LibraryView::Recent) => "Nothing played yet",
        (Level::Tracks, LibraryView::Playlists) => "Empty playlist — press p on any track to add",
        (Level::Tracks, _) => "Library is empty — press O to add music",
        (Level::Views, _) => "",
    }
}

pub fn render(frame: &mut Frame, area: Rect, lib: &LibraryBrowser, theme: &Theme, focused: bool) {
    if area.is_empty() {
        return;
    }
    let mut title = lib.breadcrumb();
    let count = match (lib.search.is_some(), lib.level) {
        (true, _) | (false, Level::Tracks) => Some(lib.tracks.len()),
        (false, Level::Groups) => Some(lib.groups.len()),
        (false, Level::Views) => None,
    };
    if let Some(n) = count {
        title.push_str(&format!(" · {n}"));
    }
    // Marks take the right slot over the sort label so a narrow panel never cuts the count.
    let right = if lib.marks.is_empty() {
        (lib.search.is_none() && lib.level == Level::Tracks && lib.view == LibraryView::AllTracks)
            .then(|| (format!("by {:?}", lib.sort), theme.muted()))
    } else {
        Some((
            format!("✓{} marked", lib.marks.len()),
            theme.fg(theme.accent),
        ))
    };
    super::section_label(
        frame.buffer_mut(),
        area,
        &title,
        right.as_ref().map(|(s, st)| (s.as_str(), *st)),
        focused,
        theme,
    );
    let inner = Rect {
        y: area.y + 1,
        height: area.height - 1,
        ..area
    };
    if inner.is_empty() {
        return;
    }
    let w = inner.width as usize;
    let mut top: Vec<Line> = Vec::new();
    let mut bottom: Vec<Line> = Vec::new();
    if let Some(q) = &lib.search {
        let caret = if lib.is_typing() { "▏" } else { "" };
        let n = match &lib.results_for {
            Some(_) if lib.tracks.len() >= SEARCH_LIMIT => format!("{SEARCH_LIMIT}+ results"),
            Some(_) => format!("{} results", lib.tracks.len()),
            None => String::new(),
        };
        let room = w.saturating_sub(width(&n) + 4);
        let text = fit_left(&format!("{q}{caret}"), room);
        let pad = w.saturating_sub(2 + width(&text) + width(&n));
        top.push(Line::from(vec![
            Span::styled("/ ", theme.fg(theme.accent).add_modifier(Modifier::BOLD)),
            Span::styled(text, theme.fg(theme.fg)),
            Span::raw(" ".repeat(pad)),
            Span::styled(n, theme.fg(theme.dim)),
        ]));
    }
    if let Some(e) = &lib.error {
        bottom.push(Line::styled(
            fit(&format!("⚠ {e}"), w),
            theme.fg(theme.warning),
        ));
    }
    if let Some(p) = &lib.prompt {
        let label = p.label(w);
        let caret = if p.typed() { "▏" } else { "" };
        let input = fit_left(
            &format!("{}{caret}", p.input),
            w.saturating_sub(width(&label)).max(1),
        );
        bottom.push(Line::from(vec![
            Span::styled(
                fit(&label, w),
                theme.fg(theme.accent2).add_modifier(Modifier::BOLD),
            ),
            Span::styled(input, theme.fg(theme.fg)),
        ]));
    }
    let h = inner.height as usize;
    let top_n = top.len().min(h);
    let bottom_n = bottom.len().min(h - top_n);
    let list_h = h - top_n - bottom_n;
    if top_n > 0 {
        frame.render_widget(
            Paragraph::new(top),
            Rect {
                height: top_n as u16,
                ..inner
            },
        );
    }
    if bottom_n > 0 {
        let skip = bottom.len() - bottom_n;
        frame.render_widget(
            Paragraph::new(bottom.into_iter().skip(skip).collect::<Vec<_>>()),
            Rect {
                y: inner.y + (h - bottom_n) as u16,
                height: bottom_n as u16,
                ..inner
            },
        );
    }
    if list_h == 0 {
        return;
    }
    let list = Rect {
        y: inner.y + top_n as u16,
        height: list_h as u16,
        ..inner
    };
    let rows: Vec<String> = match &lib.prompt {
        Some(Prompt {
            kind: PromptKind::Dups(d),
            ..
        }) => {
            frame.render_widget(Paragraph::new(dup_lines(d, w, list_h, theme)), list);
            return;
        }
        Some(Prompt {
            kind: PromptKind::AddTo(_, pl, _),
            ..
        }) => {
            let lines: Vec<Line> = if pl.is_empty() {
                vec![Line::styled(
                    fit("No playlists yet — type a name to create one", w),
                    theme.fg(theme.dim),
                )]
            } else {
                pl.iter()
                    .enumerate()
                    .take(list_h)
                    .map(|(i, r)| {
                        Line::styled(
                            row(
                                &format!("{:>2}. {}", i + 1, r.name),
                                &r.tracks.to_string(),
                                w,
                            ),
                            theme.fg(theme.fg),
                        )
                    })
                    .collect()
            };
            frame.render_widget(Paragraph::new(lines), list);
            return;
        }
        _ if lib.search.is_some() && lib.results_for.is_none() => Vec::new(),
        _ if lib.search.is_some() || lib.level == Level::Tracks => lib
            .tracks
            .iter()
            .map(|t| {
                let marked = lib.marks.contains(&t.path);
                track_row(t, lib.favs.contains(&t.path), marked, w)
            })
            .collect(),
        _ if lib.level == Level::Groups => lib
            .groups
            .iter()
            .map(|g| {
                if lib.view == LibraryView::Folders {
                    let c = g.count.to_string();
                    let l = fit_left(&g.label, w.saturating_sub(width(&c) + 3));
                    row(&format!("  {l}"), &c, w)
                } else {
                    row(&format!("  {}", g.label), &g.count.to_string(), w)
                }
            })
            .collect(),
        _ => VIEWS
            .iter()
            .zip(lib.counts)
            .enumerate()
            .map(|(i, (v, n))| {
                let mark = if i == lib.cursor { "▸" } else { " " };
                row(&format!("{mark} {}", v.label()), &n.to_string(), w)
            })
            .collect(),
    };
    let mut lines: Vec<Line> = Vec::new();
    if rows.is_empty() {
        lines.push(Line::styled(fit(empty_text(lib), w), theme.fg(theme.dim)));
    } else {
        let cursor = lib.cursor.min(rows.len() - 1);
        let off = cursor.saturating_sub(list_h - 1);
        let tracks = lib.search.is_some() || lib.level == Level::Tracks;
        for (i, r) in rows.into_iter().enumerate().skip(off).take(list_h) {
            let marked = tracks
                && lib
                    .tracks
                    .get(i)
                    .is_some_and(|t| lib.marks.contains(&t.path));
            let style = if i == cursor && focused {
                theme.highlight()
            } else if marked {
                theme.bold(theme.accent)
            } else {
                theme.fg(theme.fg)
            };
            lines.push(Line::styled(r, style));
        }
        if lib.level == Level::Views
            && lib.search.is_none()
            && lib.counts[0] == 0
            && lib.error.is_none()
            && lines.len() + 2 <= list_h
        {
            lines.push(Line::raw(""));
            lines.push(Line::styled(
                fit("Library is empty — press O to add music", w),
                theme.fg(theme.dim),
            ));
        }
    }
    frame.render_widget(Paragraph::new(lines), list);
}

/// Sidebar (§2.3, §4.3): ` LIBRARY ` label, the 8 views in a 2×4 column-major grid with
/// counts, ` FILESYSTEM ` + `Open file or folder [O]`, then a rule. `focused` = the library
/// is focused at the Views level, so the cursor lives here. VIEWS order is column-major, so
/// the existing linear ↑↓ already wraps between the two columns.
pub fn sidebar(buf: &mut Buffer, area: Rect, lib: &LibraryBrowser, theme: &Theme, focused: bool) {
    if area.height < 8 || area.width < 4 {
        return;
    }
    let l = area.width;
    let row1 = |i: u16| Rect {
        y: area.y + i,
        height: 1,
        ..area
    };
    super::section_label(buf, row1(0), "LIBRARY", None, focused, theme);
    let half = l / 2;
    for (i, (v, n)) in VIEWS.iter().zip(lib.counts).enumerate() {
        let (x, w) = if i < 4 {
            (area.x, half.saturating_sub(1))
        } else {
            (area.x + half, l - half)
        };
        let cell = Rect::new(x, area.y + 1 + (i % 4) as u16, w, 1);
        let active = *v == lib.view;
        let n = n.to_string();
        let text = fit(
            &format!("{}{}", if active { "▸ " } else { "  " }, v.label()),
            (w as usize).saturating_sub(width(&n) + 1),
        );
        let (ts, cs) = if focused && i == lib.cursor {
            buf.set_style(cell, theme.highlight());
            (theme.highlight(), theme.highlight())
        } else if active {
            (theme.bold(theme.accent), theme.muted())
        } else {
            (theme.fg(theme.fg), theme.muted())
        };
        put(buf, x, cell.y, &text, w as usize, ts);
        let nw = width(&n) as u16;
        if nw < w {
            put(buf, cell.right() - nw, cell.y, &n, nw as usize, cs);
        }
    }
    super::section_label(buf, row1(5), "FILESYSTEM", None, false, theme);
    let y = area.y + 6;
    put(
        buf,
        area.x,
        y,
        &fit("  Open file or folder", (l as usize).saturating_sub(4)),
        l as usize,
        theme.fg(theme.fg),
    );
    if l >= 4 {
        put(buf, area.right() - 3, y, "[O]", 3, theme.bold(theme.accent));
    }
    super::widgets::hline(buf, area.x, area.y + 7, l, "─", theme.fg(theme.rule));
}
