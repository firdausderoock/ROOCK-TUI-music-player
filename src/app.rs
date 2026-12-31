//! App state, event loop, integration. The `App` fields are the UI contract.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::audio::queue::{AddReport, Queue, Removal};
use crate::audio::{AudioHandle, buffer};
use crate::cli::Cli;
use crate::config::{self, Config};
use crate::dsp::{self, DspConfig, DspHandle};
use crate::input::{Action, keybindings};
use crate::library::database::{Library, Session};
use crate::library::{metadata, scanner};
use crate::types::{
    AudioCommand, AudioEvent, PlayState, StreamInfo, TrackInfo, VisMode, VisualizerSnapshot,
};
use crate::ui::file_browser::{BrowserOutcome, FileBrowser};
use crate::ui::library::LibOutcome;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Listening,
    Queue,
    Library,
    Visualizer,
}

/// Everything the UI renders. Constructible headless for render tests via `App::new`.
#[derive(Debug, Default)]
pub struct App {
    pub config: Config,
    pub queue: Queue,
    pub queue_cursor: usize,
    pub play_state: PlayState,
    /// Audible position of the current track.
    pub position: Duration,
    pub now_playing: Option<TrackInfo>,
    pub stream: Option<StreamInfo>,
    pub vis: VisualizerSnapshot,
    pub vis_mode: VisMode,
    pub fullscreen: bool,
    pub focus: Panel,
    pub browser: Option<FileBrowser>,
    pub show_help: bool,
    /// First visible help row; clamped to `help_max` (the last render's limit).
    pub help_scroll: usize,
    pub help_max: std::cell::Cell<usize>,
    /// Transient one-line message (errors, scan results).
    pub status: Option<String>,
    /// (visited, found) while a scan runs.
    pub scanning: Option<(usize, usize)>,
    /// False when no output device could be opened.
    pub audio_ok: bool,
    pub should_quit: bool,
    /// Decoded, pre-downscaled cover of the current track (None = placeholder).
    pub artwork: Option<std::sync::Arc<crate::ui::artwork::Artwork>>,
    /// Library panel state (shown when focus == Panel::Library).
    pub library: crate::ui::library::LibraryBrowser,
    /// Whether the current track is a favorite.
    pub now_playing_favorite: bool,
    /// Marked queue items (by path, so marks survive reordering).
    pub queue_marks: std::collections::HashSet<PathBuf>,
    /// "Clear queue?" y/n prompt is open; it takes the next key.
    pub confirm_clear: bool,
}

impl App {
    /// Indices of marked queue items, ascending.
    pub fn queue_marked(&self) -> Vec<usize> {
        if self.queue_marks.is_empty() {
            return Vec::new();
        }
        let items = self.queue.items.iter().enumerate();
        items
            .filter(|(_, t)| self.queue_marks.contains(&t.path))
            .map(|(i, _)| i)
            .collect()
    }

    /// Tracks a clear would remove (all but the current one).
    pub fn clearable(&self) -> usize {
        let keep = self
            .queue
            .current
            .is_some_and(|c| c < self.queue.items.len());
        self.queue.items.len() - usize::from(keep)
    }
}

fn songs(n: usize) -> String {
    format!("{n} song{}", if n == 1 { "" } else { "s" })
}

/// `Added 12 songs to queue · 3 already queued · 2 skipped` (`next`: up next, with moves).
pub fn add_status(r: AddReport, skipped: usize, next: bool) -> String {
    let mut parts = Vec::new();
    let place = if next { "up next" } else { "to queue" };
    if r.added > 0 || r.moved == 0 {
        parts.push(if r.added > 0 {
            format!("Added {} {place}", songs(r.added))
        } else {
            "Nothing added".into()
        });
    }
    if r.moved > 0 {
        parts.push(format!("moved {} up next", r.moved));
    }
    if r.already > 0 {
        parts.push(format!("{} already queued", r.already));
    }
    if skipped > 0 {
        parts.push(format!("{skipped} skipped"));
    }
    let mut s = parts.join(" · ");
    if let Some(c) = s.get(..1) {
        s = c.to_uppercase() + &s[1..];
    }
    s
}

/// What a removal holds: `'Title'` or `3 songs`.
fn removal_subject(r: &Removal) -> String {
    if r.len() == 1 {
        format!("'{}'", r.first_title())
    } else {
        songs(r.len())
    }
}

/// `· u restores it` / `· u restores them`: says what undo will bring back.
fn undo_hint(r: &Removal) -> &'static str {
    if r.len() == 1 {
        " · u restores it"
    } else {
        " · u restores them"
    }
}

impl App {
    pub fn new(config: Config) -> Self {
        let mut library = crate::ui::library::LibraryBrowser::default();
        library.dup_mode = config.dup_mode();
        Self {
            // Saved modes predate the listening view. Only explicit CLI flags override it.
            vis_mode: VisMode::Orbit,
            library,
            config,
            ..Default::default()
        }
    }

    /// Duration of the current track from the decoder, else from tags.
    pub fn duration(&self) -> Option<Duration> {
        self.stream
            .as_ref()
            .and_then(|s| s.duration)
            .or_else(|| self.now_playing.as_ref().and_then(|t| t.duration))
    }
}

/// Messages from the import worker (scan + tag reading, off the UI thread).
enum ImportMsg {
    Tracks(Vec<TrackInfo>),
    Progress(usize, usize),
    Warning(String),
    Done {
        found: usize,
        cancelled: bool,
        skipped: usize,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ImportMode {
    Enqueue,
    /// Collect tracks, then insert them after the current track.
    PlayNext,
    /// Replace queue; autoplay first track when true.
    Replace(bool),
    /// Collect tracks, then open the add-to-playlist picker.
    Playlist,
}

/// Dropping an `Import` drops `rx`; the worker's next send fails, it drops the
/// `ScanHandle`, and the scanner stops (cancellation).
struct Import {
    rx: Receiver<ImportMsg>,
    mode: ImportMode,
    first_batch: bool,
    /// Tracks gathered for `ImportMode::Playlist` and `ImportMode::PlayNext`.
    collected: Vec<TrackInfo>,
    /// Queue additions so far (`ImportMode::Enqueue`).
    report: AddReport,
}

fn spawn_import(paths: Vec<PathBuf>, recursive: bool) -> Receiver<ImportMsg> {
    let handle = scanner::scan(paths, recursive);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for ev in handle.events.iter() {
            let msg = match ev {
                scanner::ScanEvent::Batch(paths) => {
                    // Upserted into the library: read_track keeps has_cover correct.
                    ImportMsg::Tracks(paths.iter().map(|p| metadata::read_track(p)).collect())
                }
                scanner::ScanEvent::Progress { visited, found } => {
                    ImportMsg::Progress(visited, found)
                }
                scanner::ScanEvent::Warning(w) => ImportMsg::Warning(w),
                scanner::ScanEvent::Done {
                    found,
                    cancelled,
                    skipped,
                } => ImportMsg::Done {
                    found,
                    cancelled,
                    skipped,
                },
            };
            if tx.send(msg).is_err() {
                handle.cancel();
                break;
            }
        }
    });
    rx
}

/// Restores the terminal on every exit path (normal, `?` error, panic unwind).
struct TerminalGuard;
impl Drop for TerminalGuard {
    fn drop(&mut self) {
        // `ratatui::restore` prints its error with `eprintln!`, which panics if stderr is gone.
        let _ = ratatui::try_restore();
    }
}

pub struct Runtime {
    pub app: App,
    audio: Option<AudioHandle>,
    dsp: DspHandle,
    import: Option<Import>,
    /// Consecutive failed loads, to stop skipping when every file fails.
    load_errors: usize,
    db: Library,
    keymap: keybindings::Keymap,
}

impl Runtime {
    fn send(&self, cmd: AudioCommand) {
        if let Some(a) = &self.audio {
            a.send(cmd);
        }
    }

    fn play_index(&mut self, index: usize) {
        let Some(i) = self.app.queue.jump(index) else {
            return;
        };
        let track = self.app.queue.items[i].clone();
        self.app.queue_cursor = i;
        self.app.stream = None;
        self.app.position = Duration::ZERO;
        if self.audio.is_none() {
            self.app.status = Some("No audio output device: cannot play".into());
        }
        self.send(AudioCommand::Load {
            path: track.path.clone(),
            start_paused: false,
        });
        if let Err(e) = self.db.record_play(&track.path) {
            tracing::warn!("history: {e:#}");
        }
        self.app.now_playing_favorite = self.db.is_favorite(&track.path).unwrap_or(false);
        self.app.now_playing = Some(track);
    }

    fn stop(&mut self) {
        self.send(AudioCommand::Stop);
        self.app.play_state = PlayState::Stopped;
        self.app.position = Duration::ZERO;
    }

    fn start_import(&mut self, paths: Vec<PathBuf>, recursive: bool, mode: ImportMode) {
        self.app.scanning = Some((0, 0));
        self.import = Some(Import {
            rx: spawn_import(paths, recursive),
            mode,
            first_batch: true,
            collected: Vec::new(),
            report: AddReport::default(),
        });
    }

    /// Answer to the "Clear queue?" prompt: `y` clears, any other key cancels.
    fn confirm_clear(&mut self, key: &KeyEvent) {
        let app = &mut self.app;
        app.confirm_clear = false;
        if !matches!(key.code, KeyCode::Char('y' | 'Y')) {
            app.status = Some("Clear cancelled · no change".into());
            return;
        }
        let keep = app.queue.current.filter(|&c| c < app.queue.items.len());
        let kept = keep.map(|c| app.queue.items[c].title.clone());
        let n = app.queue.clear_except(keep, app.queue_cursor);
        app.queue_cursor = 0;
        app.queue_marks.clear();
        let kept = kept.map(|t| format!(" · kept '{t}'")).unwrap_or_default();
        let hint = app.queue.undo.as_ref().map_or("", undo_hint);
        app.status = Some(format!("Cleared {}{kept}{hint}", songs(n)));
    }

    /// Queue additions from the library or browser; dedupes and reports.
    fn add_to_queue(&mut self, tracks: Vec<TrackInfo>, skipped: usize, next: bool) {
        let r = if next {
            self.app.queue.play_next(tracks)
        } else {
            self.app.queue.enqueue(tracks)
        };
        self.app.status = Some(add_status(r, skipped, next));
    }

    fn handle_action(&mut self, action: Action) {
        let app = &mut self.app;
        let len = app.queue.items.len();
        if matches!(
            action,
            Action::Up
                | Action::Down
                | Action::PageUp
                | Action::PageDown
                | Action::Top
                | Action::Bottom
                | Action::MoveUp
                | Action::MoveDown
                | Action::RemoveFromQueue
        ) {
            let hidden = app.fullscreen || app.focus != Panel::Queue;
            app.fullscreen = false;
            app.focus = Panel::Queue;
            // Reveal the selection before destructive edits.
            if hidden
                && matches!(
                    action,
                    Action::RemoveFromQueue | Action::MoveUp | Action::MoveDown
                )
            {
                return;
            }
        }
        match action {
            Action::Quit => app.should_quit = true,
            Action::TogglePlay => match app.play_state {
                PlayState::Stopped if len > 0 => {
                    let i = app.queue.current.unwrap_or(app.queue_cursor);
                    self.play_index(i.min(len - 1));
                }
                PlayState::Stopped => {}
                _ => self.send(AudioCommand::TogglePause),
            },
            Action::Stop => self.stop(),
            Action::Next => match self.app.queue.next(false) {
                Some(i) => self.play_index(i),
                None => self.stop(),
            },
            Action::Prev => {
                // Restart the current track when more than 3 s in.
                if self.app.position > Duration::from_secs(3) {
                    self.send(AudioCommand::Seek(Duration::ZERO));
                } else if let Some(i) = self.app.queue.prev() {
                    self.play_index(i);
                }
            }
            Action::SeekBy(s) => self.send(AudioCommand::SeekBy(s as f64)),
            Action::VolumeBy(d) => {
                let v = (app.config.volume as i16 + d as i16).clamp(0, 100) as u8;
                app.config.volume = v;
                app.config.muted = false;
                self.send(AudioCommand::SetMuted(false));
                self.send(AudioCommand::SetVolume(v as f32 / 100.0));
            }
            Action::ToggleMute => {
                app.config.muted = !app.config.muted;
                let m = app.config.muted;
                self.send(AudioCommand::SetMuted(m));
            }
            Action::CycleVisualizer => {
                app.vis_mode = app.vis_mode.next();
            }
            Action::ToggleFullscreen => app.fullscreen = !app.fullscreen,
            Action::CycleTheme => {
                let i = config::THEMES
                    .iter()
                    .position(|t| *t == app.config.theme)
                    .unwrap_or(0);
                app.config.theme = config::THEMES[(i + 1) % config::THEMES.len()].into();
                app.status = Some(format!("Theme: {}", app.config.theme));
            }
            Action::ToggleShuffle => {
                app.queue.toggle_shuffle();
                app.config.shuffle = app.queue.shuffle;
            }
            Action::CycleRepeat => {
                app.queue.cycle_repeat();
                app.config.repeat = app.queue.repeat;
            }
            Action::OpenBrowser => {
                let start = app
                    .config
                    .last_dir
                    .clone()
                    .filter(|d| d.is_dir())
                    .or_else(|| std::env::current_dir().ok())
                    .unwrap_or_else(|| PathBuf::from("."));
                app.browser = Some(FileBrowser::new(start, app.config.show_hidden));
            }
            Action::Confirm if len > 0 => {
                let i = app.queue_cursor.min(len - 1);
                self.play_index(i);
            }
            Action::Confirm => {}
            Action::Back => {
                if app.show_help {
                    app.show_help = false;
                } else if app.fullscreen {
                    app.fullscreen = false;
                } else if app.focus != Panel::Listening {
                    app.focus = Panel::Listening;
                    app.queue_cursor = app.queue.current.unwrap_or(app.queue_cursor);
                } else if self.import.take().is_some() {
                    self.app.scanning = None;
                    self.app.status = Some("Scan cancelled".into());
                }
            }
            Action::Up => app.queue_cursor = app.queue_cursor.saturating_sub(1),
            Action::Down => app.queue_cursor = (app.queue_cursor + 1).min(len.saturating_sub(1)),
            Action::PageUp => app.queue_cursor = app.queue_cursor.saturating_sub(10),
            Action::PageDown => {
                app.queue_cursor = (app.queue_cursor + 10).min(len.saturating_sub(1))
            }
            Action::Top => app.queue_cursor = 0,
            Action::Bottom => app.queue_cursor = len.saturating_sub(1),
            Action::RemoveFromQueue if len > 0 => {
                let marked = app.queue_marked();
                let targets = if marked.is_empty() {
                    vec![app.queue_cursor.min(len - 1)]
                } else {
                    marked
                };
                let was_current = app.queue.current.is_some_and(|c| targets.contains(&c));
                let cursor = app.queue_cursor;
                let n = app.queue.remove_many(&targets, cursor, false);
                let before = targets.iter().filter(|&&i| i < cursor).count();
                app.queue_cursor = (cursor - before).min(app.queue.items.len().saturating_sub(1));
                app.queue_marks.clear();
                if let Some(u) = &app.queue.undo {
                    app.status = Some(format!("Removed {}{}", removal_subject(u), undo_hint(u)));
                }
                if was_current && n > 0 {
                    self.stop();
                    self.app.now_playing = None;
                    self.app.stream = None;
                }
            }
            Action::RemoveFromQueue => {}
            Action::ToggleMark | Action::UndoRemove | Action::ClearQueue
                if app.fullscreen || app.focus != Panel::Queue => {}
            Action::ToggleMark if len > 0 => {
                let i = app.queue_cursor.min(len - 1);
                let p = app.queue.items[i].path.clone();
                if !app.queue_marks.remove(&p) {
                    app.queue_marks.insert(p);
                }
                app.queue_cursor = (i + 1).min(len - 1);
            }
            Action::ToggleMark => {}
            Action::UndoRemove => {
                let what = app.queue.undo.as_ref().map(removal_subject);
                match (app.queue.undo_remove(), what) {
                    (Some((_, cursor)), Some(what)) => {
                        app.queue_cursor = cursor;
                        app.status = Some(format!("Restored {what}"));
                    }
                    _ => app.status = Some("Nothing to undo in the queue".into()),
                }
            }
            Action::ClearQueue => match app.clearable() {
                0 => app.status = Some("Nothing to clear".into()),
                _ => app.confirm_clear = true,
            },
            Action::MoveUp | Action::MoveDown if len > 1 => {
                let from = app.queue_cursor.min(len - 1);
                let to = if action == Action::MoveUp {
                    from.saturating_sub(1)
                } else {
                    (from + 1).min(len - 1)
                };
                app.queue.move_item(from, to);
                app.queue_cursor = to;
            }
            Action::MoveUp | Action::MoveDown => {}
            Action::ToggleFavorite => {
                // Favorite the playing track, else the one under the queue cursor.
                let path = app
                    .now_playing
                    .as_ref()
                    .or(app.queue.items.get(app.queue_cursor))
                    .map(|t| t.path.clone());
                if let Some(path) = path {
                    match self.db.toggle_favorite(&path) {
                        Ok(fav) => {
                            if app.now_playing.as_ref().map(|t| &t.path) == Some(&path) {
                                app.now_playing_favorite = fav;
                            }
                            app.status = Some(
                                if fav {
                                    "♥ Added to favorites"
                                } else {
                                    "Removed from favorites"
                                }
                                .into(),
                            );
                            app.library.refresh(&self.db);
                        }
                        Err(e) => app.status = Some(format!("Favorite failed: {e}")),
                    }
                }
            }
            Action::Search => {
                app.fullscreen = false;
                app.focus = Panel::Library;
                app.library.search = Some(String::new());
            }
            Action::FocusNext | Action::FocusPrev => {
                app.fullscreen = false;
                let panels = [
                    Panel::Listening,
                    Panel::Library,
                    Panel::Visualizer,
                    Panel::Queue,
                ];
                let i = panels
                    .iter()
                    .position(|p| *p == app.focus)
                    .unwrap_or_default();
                let step = if action == Action::FocusNext {
                    1
                } else {
                    panels.len() - 1
                };
                app.focus = panels[(i + step) % panels.len()];
                if app.focus == Panel::Listening {
                    app.queue_cursor = app.queue.current.unwrap_or(app.queue_cursor);
                }
            }
            Action::ToggleHelp => {
                app.show_help = !app.show_help;
                app.help_scroll = 0;
            }
        }
    }

    fn handle_key(&mut self, key: KeyEvent) {
        if key.kind == KeyEventKind::Release {
            return;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.app.should_quit = true;
            return;
        }
        if let Some(browser) = self.app.browser.as_mut() {
            let outcome = browser.handle_key(&key);
            let cwd = browser.cwd.clone();
            self.app.config.show_hidden = browser.show_hidden;
            match outcome {
                BrowserOutcome::None => {}
                BrowserOutcome::Close => {
                    self.app.config.last_dir = Some(cwd);
                    self.app.browser = None;
                }
                BrowserOutcome::Enqueue(paths) => {
                    self.app.config.last_dir = Some(cwd);
                    self.app.status = Some(format!("Queueing {} item(s)…", paths.len()));
                    self.start_import(paths, true, ImportMode::Enqueue);
                }
                BrowserOutcome::PlayNext(paths) => {
                    self.app.config.last_dir = Some(cwd);
                    self.app.status = Some(format!("Queueing {} item(s) up next…", paths.len()));
                    self.start_import(paths, true, ImportMode::PlayNext);
                }
                BrowserOutcome::Replace(paths) => {
                    self.app.config.last_dir = Some(cwd);
                    self.app.browser = None;
                    self.app.queue_marks.clear();
                    self.start_import(paths, true, ImportMode::Replace(true));
                }
                BrowserOutcome::AddToPlaylist(paths) => {
                    self.app.config.last_dir = Some(cwd);
                    self.app.browser = None;
                    self.app.status = Some("Esc cancels the scan".into());
                    self.start_import(paths, true, ImportMode::Playlist);
                }
            }
            return;
        }
        if self.app.confirm_clear {
            self.confirm_clear(&key);
            return;
        }
        if key.code == KeyCode::Esc
            && self
                .import
                .as_ref()
                .is_some_and(|i| i.mode == ImportMode::Playlist)
            && !self.app.library.is_prompting()
            && !self.app.library.is_typing()
        {
            self.import = None;
            self.app.scanning = None;
            self.app.status = Some("Scan cancelled · no change".into());
            return;
        }
        if self.app.show_help {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('?' | 'q')) {
                self.app.show_help = false;
            } else {
                crate::ui::help::scroll(&mut self.app, &key);
            }
            return;
        }
        if self.app.focus == Panel::Library && !self.app.fullscreen {
            if key.code == KeyCode::Esc && self.app.library.at_views() {
                self.handle_action(Action::Back);
                return;
            }
            match self
                .app
                .library
                .handle_key(&key, &mut self.db, &self.app.queue.items)
            {
                LibOutcome::Unhandled => {}
                LibOutcome::None => return,
                LibOutcome::Status(s) => {
                    self.app.status = Some(s);
                    return;
                }
                LibOutcome::Play { tracks, start } => {
                    self.app.queue.replace(tracks);
                    self.app.queue_marks.clear();
                    self.play_index(start);
                    return;
                }
                LibOutcome::Enqueue(tracks) => {
                    self.add_to_queue(tracks, 0, false);
                    return;
                }
                LibOutcome::PlayNext(tracks) => {
                    self.add_to_queue(tracks, 0, true);
                    return;
                }
                LibOutcome::ImportPaths(paths) => {
                    self.start_import(paths, false, ImportMode::Enqueue);
                    return;
                }
            }
        }
        if let Some(a) = self.keymap.map(&key) {
            self.handle_action(a);
        }
    }

    fn poll_visualizer(&mut self) {
        match self.app.play_state {
            PlayState::Paused if self.app.vis_mode == VisMode::Orbit => (),
            PlayState::Stopped => self.app.vis = VisualizerSnapshot::default(),
            _ => {
                let snap = self.dsp.snapshot();
                if self.audio.as_ref().is_some_and(|a| {
                    a.status
                        .generation
                        .load(std::sync::atomic::Ordering::Relaxed)
                        != snap.generation
                }) {
                    self.app.vis = VisualizerSnapshot::default();
                } else {
                    self.app.vis = snap;
                }
            }
        }
    }

    fn poll_audio(&mut self) {
        let Some(audio) = &self.audio else { return };
        let current_gen = audio
            .status
            .generation
            .load(std::sync::atomic::Ordering::Relaxed);
        let mut events = Vec::new();
        loop {
            match audio.events.try_recv() {
                Ok(e) => events.push(e),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.app.audio_ok = false;
                    self.app.status = Some("Audio engine stopped".into());
                    break;
                }
            }
        }
        if self.app.play_state != PlayState::Stopped {
            self.app.position = audio.status.position();
        }
        for ev in events {
            match ev {
                AudioEvent::Started {
                    generation, stream, ..
                } if generation == current_gen => {
                    self.load_errors = 0;
                    self.app.stream = Some(stream);
                }
                AudioEvent::Finished { generation } if generation == current_gen => {
                    match self.app.queue.next(true) {
                        Some(i) => self.play_index(i),
                        None => {
                            self.app.play_state = PlayState::Stopped;
                            self.app.position = Duration::ZERO;
                        }
                    }
                }
                AudioEvent::State(s) => self.app.play_state = s,
                AudioEvent::Error { path, message } => {
                    tracing::warn!(?path, %message, "audio error");
                    let name = path
                        .as_deref()
                        .and_then(Path::file_name)
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.app.status = Some(format!("Cannot play {name}: {message}"));
                    // Skip unplayable files; stop once every queue item failed.
                    if path.is_some() {
                        self.load_errors += 1;
                        if self.load_errors < self.app.queue.items.len() {
                            if let Some(i) = self.app.queue.next(false) {
                                self.play_index(i);
                            }
                        } else {
                            self.load_errors = 0;
                            self.app.play_state = PlayState::Stopped;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn poll_import(&mut self) {
        let Some(imp) = self.import.as_mut() else {
            return;
        };
        let mut done = false;
        let mut play_first = false;
        loop {
            match imp.rx.try_recv() {
                Ok(ImportMsg::Tracks(tracks)) => {
                    if let Err(e) = self.db.upsert_tracks(&tracks) {
                        tracing::warn!("library upsert: {e:#}");
                    }
                    if matches!(imp.mode, ImportMode::Playlist | ImportMode::PlayNext) {
                        imp.collected.extend(tracks);
                    } else if matches!(imp.mode, ImportMode::Replace(_)) && imp.first_batch {
                        self.app.queue.replace(tracks);
                        self.app.queue_cursor = 0;
                        play_first = imp.mode == ImportMode::Replace(true);
                    } else if imp.mode == ImportMode::Enqueue {
                        imp.report.merge(self.app.queue.enqueue(tracks));
                    } else {
                        self.app.queue.add(tracks);
                    }
                    imp.first_batch = false;
                }
                Ok(ImportMsg::Progress(v, f)) => self.app.scanning = Some((v, f)),
                Ok(ImportMsg::Warning(w)) => {
                    tracing::warn!("scan: {w}");
                    self.app.status = Some(w);
                }
                Ok(ImportMsg::Done {
                    found,
                    cancelled,
                    skipped,
                }) => {
                    if imp.mode == ImportMode::Playlist && !cancelled {
                        let tracks = std::mem::take(&mut imp.collected);
                        self.app.fullscreen = false;
                        self.app.focus = Panel::Library;
                        self.app.status = None;
                        if let LibOutcome::Status(s) =
                            self.app.library.begin_add(tracks, skipped, &self.db)
                        {
                            self.app.status = Some(s);
                        }
                    } else if imp.mode == ImportMode::Enqueue && !cancelled && found > 0 {
                        self.app.status = Some(add_status(imp.report, skipped, false));
                    } else if imp.mode == ImportMode::PlayNext && !cancelled && found > 0 {
                        // Whole scan at once, so the picks stay in scan order up next.
                        let tracks = std::mem::take(&mut imp.collected);
                        let r = self.app.queue.play_next(tracks);
                        self.app.status = Some(add_status(r, skipped, true));
                    } else {
                        self.app.status = Some(if cancelled {
                            format!("Scan cancelled ({found} tracks)")
                        } else if found == 0 {
                            match skipped {
                                0 => "No playable audio files found".into(),
                                n => format!("No playable audio files found · {n} skipped"),
                            }
                        } else {
                            format!("Added {found} track(s)")
                        });
                    }
                    done = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    done = true;
                    break;
                }
            }
        }
        if done {
            self.import = None;
            self.app.scanning = None;
            self.app.library.refresh(&self.db);
        }
        if play_first {
            self.play_index(0);
        }
    }

    fn shutdown(&mut self) {
        // Silence first: saving below must not keep the music going.
        self.send(AudioCommand::Shutdown);
        if let Err(e) = self.app.config.save() {
            tracing::warn!("config save failed: {e}");
        }
        let session = Session {
            queue: self
                .app
                .queue
                .items
                .iter()
                .map(|t| t.path.clone())
                .collect(),
            current: self.app.queue.current,
            position_ms: self.app.position.as_millis() as u64,
        };
        if let Err(e) = self.db.save_session(&session) {
            tracing::warn!("session save failed: {e:#}");
        }
        self.import = None;
    }
}

fn init_logging() {
    let Some(dirs) = config::dirs() else { return };
    let dir = dirs.data_dir();
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    if let Ok(file) = std::fs::File::create(dir.join("roock.log")) {
        let _ = tracing_subscriber::fmt()
            .with_writer(std::sync::Mutex::new(file))
            .with_ansi(false)
            .try_init();
    }
}

pub fn run(cli: Cli) -> anyhow::Result<()> {
    if cli.list_devices {
        for d in crate::audio::list_devices() {
            println!("{d}");
        }
        return Ok(());
    }
    init_logging();
    let (mut config, warnings) = Config::load();
    for w in &warnings {
        tracing::warn!("config: {w}");
    }
    let (keymap, key_warnings) = keybindings::Keymap::from_config(&config.keys);
    for w in &key_warnings {
        tracing::warn!("config: {w}");
    }
    let device = cli.device.clone().or_else(|| config.output_device.clone());
    if let Some(t) = &cli.theme {
        let Some(name) = config::resolve_theme(t) else {
            anyhow::bail!(
                "unknown theme '{t}'. Available: {}",
                config::THEMES.join(", ")
            );
        };
        config.theme = name.into();
    }
    let mut paths = cli.paths.clone();
    paths.extend(cli.directory.clone());
    for p in &paths {
        anyhow::ensure!(p.exists(), "no such file or directory: {}", p.display());
    }

    let (tap_w, tap_r) = buffer::pcm_tap(1 << 16);
    let audio = match crate::audio::start(tap_w, device) {
        Ok(a) => Some(a),
        Err(e) => {
            tracing::error!("audio unavailable: {e:#}");
            None
        }
    };
    let dsp = dsp::spawn(
        tap_r,
        DspConfig {
            fft_size: config.fft_size,
            bands: config.bands,
            fps: config.fps,
            sensitivity: config.sensitivity,
            ..DspConfig::default()
        },
    );

    let mut app = App::new(config.clone());
    if let Some(mode) = cli.visualizer {
        app.vis_mode = mode;
    }
    app.audio_ok = audio.is_some();
    app.queue.repeat = config.repeat;
    if config.shuffle {
        app.queue.toggle_shuffle();
    }
    if !app.audio_ok {
        app.status = Some("No audio output device found — playback disabled".into());
    }
    let db = Library::default_path()
        .ok_or_else(|| anyhow::anyhow!("no data directory"))
        .and_then(|p| Library::open(&p))
        .or_else(|e| {
            tracing::error!("library database unavailable, using in-memory: {e:#}");
            app.status = Some("Library database unavailable — changes won't be saved".into());
            Library::open_in_memory()
        })?;
    app.library.refresh(&db);
    let mut rt = Runtime {
        app,
        audio,
        dsp,
        import: None,
        load_errors: 0,
        db,
        keymap,
    };
    rt.send(AudioCommand::SetVolume(config.volume as f32 / 100.0));
    rt.send(AudioCommand::SetMuted(config.muted));
    if !paths.is_empty() {
        // Folders given without --recursive list one level; --directory implies the user
        // pointed at a library root, so it follows --recursive too.
        rt.start_import(paths, cli.recursive, ImportMode::Replace(!cli.no_autoplay));
    } else if let Some(s) = rt.db.load_session() {
        // Restore the last queue without autoplay; moved/deleted files are dropped.
        let tracks: Vec<TrackInfo> = s
            .queue
            .iter()
            .filter(|p| p.exists())
            .map(|p| metadata::queue_track(p))
            .collect();
        if !tracks.is_empty() {
            let cur = s.current.and_then(|c| s.queue.get(c)).cloned();
            rt.app.queue.replace(tracks);
            if let Some(i) = cur.and_then(|c| rt.app.queue.items.iter().position(|t| t.path == c)) {
                rt.app.queue_cursor = i;
            }
            rt.app.status = Some(format!(
                "Restored queue ({} tracks)",
                rt.app.queue.items.len()
            ));
        }
    }

    let quit = Arc::new(AtomicBool::new(false));
    let hangup = Arc::new(AtomicBool::new(false));
    // Closing the window sends SIGHUP; `kill` sends SIGTERM. Without this the default action
    // kills roock before the queue, position and settings are saved.
    #[cfg(unix)]
    {
        use signal_hook::{consts, flag};
        let flags = [
            (consts::SIGHUP, &hangup),
            (consts::SIGHUP, &quit),
            (consts::SIGTERM, &quit),
            (consts::SIGINT, &quit),
        ];
        for (sig, f) in flags {
            if let Err(e) = flag::register(sig, Arc::clone(f)) {
                tracing::warn!("signal {sig} handler: {e}");
            }
        }
    }
    let mut terminal = ratatui::try_init()?;
    let guard = TerminalGuard;
    let result = event_loop(&mut terminal, &mut rt, &quit);
    // Runs on every loop exit, including the terminal going away mid-draw (EIO).
    rt.shutdown();
    if hangup.load(Ordering::Relaxed) || terminal_gone(&result) {
        // The window is gone: restoring it or printing an error would only fail on a dead
        // terminal (and a failed write to stderr aborts). Exit quietly; state is saved.
        tracing::info!("terminal closed; exiting");
        std::mem::forget(guard);
        std::mem::forget(terminal);
        return Ok(());
    }
    drop(guard);
    result
}

/// True when the loop ended because the terminal device went away (EIO after a window close).
fn terminal_gone(result: &anyhow::Result<()>) -> bool {
    const EIO: i32 = 5; // same value on macOS and Linux
    result.as_ref().err().is_some_and(|e| {
        e.chain()
            .filter_map(|c| c.downcast_ref::<std::io::Error>())
            .any(|io| io.raw_os_error() == Some(EIO))
    })
}

fn event_loop(
    terminal: &mut ratatui::DefaultTerminal,
    rt: &mut Runtime,
    quit: &AtomicBool,
) -> anyhow::Result<()> {
    let input = spawn_input()?;
    let mut last_draw = Instant::now() - Duration::from_secs(1);
    let mut dirty = true;
    while !rt.app.should_quit && !quit.load(Ordering::Relaxed) {
        let fps = rt.app.config.fps.clamp(15, 60);
        // A paused Orbit deliberately retains an active snapshot.
        let idle = rt.app.play_state != PlayState::Playing
            && (rt.app.vis_mode == VisMode::Orbit || !rt.app.vis.active);
        let frame = Duration::from_secs_f64(1.0 / if idle { 4.0 } else { fps as f64 });
        // Capped so a quit signal is noticed within 50 ms even while idle at 4 FPS.
        let timeout = frame
            .saturating_sub(last_draw.elapsed())
            .min(Duration::from_millis(50));
        let mut next = match input.recv_timeout(timeout) {
            Ok(ev) => Some(ev),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => anyhow::bail!("terminal input stopped"),
        };
        // Drain queued input before drawing so held keys don't lag.
        while let Some(ev) = next {
            if let Event::Key(k) = ev? {
                rt.handle_key(k);
            }
            dirty = true;
            next = input.try_recv().ok();
        }
        rt.poll_audio();
        rt.poll_import();
        if dirty || last_draw.elapsed() >= frame {
            rt.poll_visualizer();
            terminal.draw(|f| crate::ui::draw(f, &rt.app))?;
            last_draw = Instant::now();
            dirty = false;
        }
    }
    Ok(())
}

/// Reads terminal input on its own thread. Once the window closes, crossterm keeps re-reading
/// the dead terminal without returning; off the main thread, that cannot stop the quit signal
/// from saving the session and exiting.
fn spawn_input() -> anyhow::Result<Receiver<std::io::Result<Event>>> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("roock-input".into())
        .spawn(move || {
            loop {
                let ev = event::read();
                let failed = ev.is_err();
                if tx.send(ev).is_err() || failed {
                    break;
                }
            }
        })?;
    Ok(rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::analyzer::tests::stereo_sine;

    fn headless() -> Runtime {
        let (_, tap) = buffer::pcm_tap(64);
        Runtime {
            app: App::new(Config::default()),
            audio: None,
            dsp: dsp::spawn(tap, DspConfig::default()),
            import: None,
            load_errors: 0,
            db: Library::open_in_memory().unwrap(),
            keymap: Default::default(),
        }
    }

    #[test]
    fn paused_orbit_holds_last_frame_while_dsp_decays() {
        let mut rt = headless();
        let mut analyzer = dsp::Analyzer::new(&DspConfig::default(), 48_000);
        analyzer.push(&stereo_sine(48000, 4096, 80., 440., 0));
        *rt.dsp.latest.lock().unwrap() = analyzer.analyze(true).clone();
        rt.app.play_state = PlayState::Playing;
        rt.poll_visualizer();
        let before = rt.app.vis.clone();
        assert!(before.rms_left > 0.);
        rt.app.play_state = PlayState::Paused;
        *rt.dsp.latest.lock().unwrap() = analyzer.analyze(false).clone();
        rt.poll_visualizer();
        assert!(rt.app.vis == before, "pause must hold the full snapshot");
        rt.app.play_state = PlayState::Stopped;
        rt.poll_visualizer();
        assert_eq!(rt.app.vis, VisualizerSnapshot::default());
    }

    #[test]
    fn listening_navigation() {
        let mut rt = headless();
        for (key, panel) in [
            (KeyCode::Tab, Panel::Library),
            (KeyCode::Tab, Panel::Visualizer),
            (KeyCode::Tab, Panel::Queue),
            (KeyCode::Esc, Panel::Listening),
            (KeyCode::BackTab, Panel::Queue),
            (KeyCode::Tab, Panel::Listening),
            (KeyCode::Down, Panel::Queue),
            (KeyCode::Esc, Panel::Listening),
        ] {
            rt.handle_key(KeyEvent::new(key, KeyModifiers::NONE));
            assert_eq!(rt.app.focus, panel);
        }
        rt.handle_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE));
        assert!(rt.app.fullscreen);
        assert_eq!(rt.app.vis_mode, VisMode::Orbit);
        rt.handle_key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::NONE));
        assert_eq!(rt.app.vis_mode, VisMode::Spectrum);
    }

    #[test]
    fn import_stores_has_cover() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let fx = dir.join("sine_cover.mp3");
        let mut rt = headless();
        // Stale row from a cover-less read must be overwritten, not kept.
        rt.db.upsert_tracks(&[metadata::queue_track(&fx)]).unwrap();
        rt.start_import(vec![fx], false, ImportMode::Enqueue);
        let deadline = Instant::now() + Duration::from_secs(10);
        while rt.import.is_some() {
            assert!(Instant::now() < deadline, "import timed out");
            rt.poll_import();
            std::thread::sleep(Duration::from_millis(5));
        }
        let rows = rt.db.tracks_in_folder(&dir).unwrap();
        let row = rows
            .iter()
            .find(|t| t.path.ends_with("sine_cover.mp3"))
            .expect("imported row");
        assert!(row.has_cover);
    }

    fn key(rt: &mut Runtime, code: KeyCode) {
        rt.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn wait_import(rt: &mut Runtime) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while rt.import.is_some() {
            assert!(Instant::now() < deadline, "import timed out");
            rt.poll_import();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Folder tree from the committed fixtures: `10.wav`, `2.wav`, `sub/1.wav`, `.hid/x.wav`,
    /// `notes.txt`.
    fn folder() -> tempfile::TempDir {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sine.wav");
        let t = tempfile::Builder::new().prefix("roock").tempdir().unwrap();
        for p in ["10.wav", "2.wav", "sub/1.wav", ".hid/x.wav"] {
            let dst = t.path().join(p);
            std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
            std::fs::copy(&src, dst).unwrap();
        }
        std::fs::write(t.path().join("notes.txt"), "x").unwrap();
        t
    }

    #[test]
    fn browser_folder_to_playlist() {
        let t = folder();
        let mut rt = headless();
        rt.app.browser = Some(FileBrowser::new(t.path().into(), false));
        key(&mut rt, KeyCode::Char('h'));
        let b = rt.app.browser.as_mut().unwrap();
        assert_eq!(b.current().map(|e| e.path.as_path()), Some(t.path()));
        key(&mut rt, KeyCode::Char('p'));
        assert!(rt.app.browser.is_none());
        assert!(rt.import.is_some(), "folder scan runs in the background");
        wait_import(&mut rt);
        assert_eq!(rt.app.focus, Panel::Library);
        assert!(rt.app.library.is_prompting(), "picker opens after the scan");
        for c in "Mix".chars() {
            key(&mut rt, KeyCode::Char(c));
        }
        key(&mut rt, KeyCode::Enter);
        assert_eq!(
            rt.app.status.as_deref(),
            Some("✓ 'Mix' · +3 added · 2 skipped · u undo")
        );
        let id = rt.db.playlists().unwrap()[0].id;
        let names: Vec<PathBuf> = rt
            .db
            .playlist_tracks(id)
            .unwrap()
            .iter()
            .map(|x| x.path.strip_prefix(t.path()).unwrap().to_path_buf())
            .collect();
        assert_eq!(names, ["2.wav", "10.wav", "sub/1.wav"].map(PathBuf::from));
    }

    #[cfg(unix)]
    #[test]
    fn browser_folder_to_playlist_counts_symlinked_duplicate() {
        let t = folder();
        std::os::unix::fs::symlink(t.path().join("2.wav"), t.path().join("link.wav")).unwrap();
        let mut rt = headless();
        rt.start_import(vec![t.path().into()], true, ImportMode::Playlist);
        wait_import(&mut rt);
        for c in "Mix".chars() {
            key(&mut rt, KeyCode::Char(c));
        }
        key(&mut rt, KeyCode::Enter);
        assert_eq!(
            rt.app.status.as_deref(),
            Some("✓ 'Mix' · +3 added · 3 skipped · u undo")
        );
    }

    #[test]
    fn esc_cancels_playlist_scan() {
        let t = folder();
        let mut rt = headless();
        rt.start_import(vec![t.path().into()], true, ImportMode::Playlist);
        key(&mut rt, KeyCode::Esc);
        assert!(rt.import.is_none());
        assert_eq!(rt.app.status.as_deref(), Some("Scan cancelled · no change"));
        assert!(!rt.app.library.is_prompting());
        assert!(rt.db.playlists().unwrap().is_empty());
    }

    fn titles(rt: &Runtime) -> Vec<String> {
        rt.app.queue.items.iter().map(|t| t.title.clone()).collect()
    }

    /// Queue of `n` tracks named "0".."n-1", track `cur` current, queue panel focused.
    fn queued(n: usize, cur: usize) -> Runtime {
        let mut rt = headless();
        let tracks = (0..n)
            .map(|i| TrackInfo {
                path: PathBuf::from(format!("/nonexistent/roock/{i}.flac")),
                title: i.to_string(),
                ..Default::default()
            })
            .collect();
        rt.app.queue.replace(tracks);
        rt.app.queue.jump(cur);
        rt.app.now_playing = rt.app.queue.current_track().cloned();
        rt.app.play_state = PlayState::Playing;
        rt.app.focus = Panel::Queue;
        rt
    }

    #[test]
    fn queue_mark_remove_undo_keys() {
        let mut rt = queued(6, 3);
        rt.app.queue_cursor = 0;
        key(&mut rt, KeyCode::Char('c')); // marks 0, cursor 1
        key(&mut rt, KeyCode::Down);
        key(&mut rt, KeyCode::Insert); // marks 2, cursor 3
        assert_eq!(rt.app.queue_marked(), [0, 2]);
        key(&mut rt, KeyCode::Char('d'));
        assert_eq!(titles(&rt), ["1", "3", "4", "5"]);
        assert_eq!(rt.app.queue.current, Some(1), "current remapped");
        assert_eq!(rt.app.queue_cursor, 1, "cursor stays on '3'");
        assert!(rt.app.queue_marks.is_empty());
        assert_eq!(rt.app.play_state, PlayState::Playing);
        assert_eq!(
            rt.app.status.as_deref(),
            Some("Removed 2 songs · u restores them")
        );
        key(&mut rt, KeyCode::Char('u'));
        assert_eq!(titles(&rt), ["0", "1", "2", "3", "4", "5"]);
        assert_eq!((rt.app.queue.current, rt.app.queue_cursor), (Some(3), 3));
        assert_eq!(rt.app.status.as_deref(), Some("Restored 2 songs"));
        key(&mut rt, KeyCode::Char('u'));
        assert_eq!(
            rt.app.status.as_deref(),
            Some("Nothing to undo in the queue")
        );
        // No marks: `d` removes the cursor item; removing the playing track stops.
        key(&mut rt, KeyCode::Char('d'));
        assert_eq!(
            rt.app.status.as_deref(),
            Some("Removed '3' · u restores it")
        );
        assert_eq!(rt.app.play_state, PlayState::Stopped);
        assert!(rt.app.now_playing.is_none());
        key(&mut rt, KeyCode::Char('u'));
        assert_eq!(titles(&rt), ["0", "1", "2", "3", "4", "5"]);
        assert_eq!(rt.app.queue.current, Some(3));
    }

    #[test]
    fn queue_keys_do_nothing_outside_the_queue_panel() {
        let mut rt = queued(4, 1);
        rt.app.focus = Panel::Listening;
        for c in ['c', 'u', 'C'] {
            key(&mut rt, KeyCode::Char(c));
        }
        assert!(rt.app.queue_marks.is_empty() && !rt.app.confirm_clear);
        // Typing in library search never reaches the queue keys.
        rt.app.focus = Panel::Library;
        key(&mut rt, KeyCode::Char('/'));
        for c in "cuCde".chars() {
            key(&mut rt, KeyCode::Char(c));
        }
        assert_eq!(rt.app.library.search.as_deref(), Some("cuCde"));
        assert_eq!(rt.app.queue.items.len(), 4);
        assert!(!rt.app.confirm_clear);
    }

    #[test]
    fn clear_queue_confirm_keeps_playing_track_and_undoes() {
        let mut rt = queued(5, 2);
        key(&mut rt, KeyCode::Char('C'));
        assert!(rt.app.confirm_clear);
        key(&mut rt, KeyCode::Char('n'));
        assert!(!rt.app.confirm_clear);
        assert_eq!(rt.app.queue.items.len(), 5);
        assert_eq!(
            rt.app.status.as_deref(),
            Some("Clear cancelled · no change")
        );
        key(&mut rt, KeyCode::Char('C'));
        // The prompt takes the key: `q` cancels instead of quitting.
        key(&mut rt, KeyCode::Char('q'));
        assert!(!rt.app.should_quit && rt.app.queue.items.len() == 5);
        key(&mut rt, KeyCode::Char('C'));
        key(&mut rt, KeyCode::Char('y'));
        assert_eq!(titles(&rt), ["2"]);
        assert_eq!(rt.app.queue.current, Some(0));
        assert_eq!(rt.app.play_state, PlayState::Playing);
        assert_eq!(
            rt.app.status.as_deref(),
            Some("Cleared 4 songs · kept '2' · u restores them")
        );
        key(&mut rt, KeyCode::Char('u'));
        assert_eq!(titles(&rt), ["0", "1", "2", "3", "4"]);
        assert_eq!(rt.app.queue.current, Some(2));
        // Only the playing track left: nothing to clear.
        let mut rt = queued(1, 0);
        key(&mut rt, KeyCode::Char('C'));
        assert!(!rt.app.confirm_clear);
        assert_eq!(rt.app.status.as_deref(), Some("Nothing to clear"));
    }

    #[test]
    fn browser_play_next_folder_and_enqueue_dedupe() {
        let t = folder();
        let mut rt = headless();
        let extra = TrackInfo::from_path(t.path().join("sub/1.wav"));
        let now = TrackInfo::from_path("/nonexistent/roock/now.flac");
        rt.app.queue.replace(vec![now, extra]);
        rt.app.queue.jump(0);
        rt.app.browser = Some(FileBrowser::new(t.path().into(), false));
        key(&mut rt, KeyCode::Char('h'));
        key(&mut rt, KeyCode::Char('e'));
        wait_import(&mut rt);
        let names: Vec<_> = rt
            .app
            .queue
            .items
            .iter()
            .map(|t| t.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["now.flac", "2.wav", "10.wav", "1.wav"]);
        // 2 = notes.txt + the hidden folder; "1" was queued, so it moved up next.
        assert_eq!(
            rt.app.status.as_deref(),
            Some("Added 2 songs up next · moved 1 up next · 2 skipped")
        );
        // Append the same folder again: everything is already queued.
        let b = rt.app.browser.as_mut().unwrap();
        assert_eq!(b.current().map(|e| e.path.as_path()), Some(t.path()));
        key(&mut rt, KeyCode::Char('a'));
        wait_import(&mut rt);
        assert_eq!(rt.app.queue.items.len(), 4);
        assert_eq!(
            rt.app.status.as_deref(),
            Some("Nothing added · 3 already queued · 2 skipped")
        );
    }

    #[test]
    fn library_play_next_key_and_playlist_export_kept() {
        let t = folder();
        let mut rt = queued(2, 0);
        rt.start_import(vec![t.path().into()], true, ImportMode::Playlist);
        wait_import(&mut rt);
        for c in "Mix".chars() {
            key(&mut rt, KeyCode::Char(c));
        }
        key(&mut rt, KeyCode::Enter);
        rt.app.queue.replace(Vec::new());
        rt.app
            .queue
            .add(vec![TrackInfo::from_path("/nonexistent/roock/now.flac")]);
        rt.app.queue.jump(0);
        // All tracks: `e` plays the cursor track next.
        rt.app.focus = Panel::Library;
        rt.app.library = Default::default();
        rt.app.library.refresh(&rt.db);
        key(&mut rt, KeyCode::Enter);
        key(&mut rt, KeyCode::Char('e'));
        assert_eq!(rt.app.queue.items.len(), 2);
        assert_eq!(rt.app.status.as_deref(), Some("Added 1 song up next"));
        // Inside a playlist `e` still opens Export; `E` plays next.
        key(&mut rt, KeyCode::Esc);
        for _ in 0..7 {
            key(&mut rt, KeyCode::Down);
        }
        key(&mut rt, KeyCode::Enter); // Playlists
        key(&mut rt, KeyCode::Enter); // Mix
        key(&mut rt, KeyCode::Char('e'));
        assert!(rt.app.library.is_prompting(), "export prompt");
        key(&mut rt, KeyCode::Esc);
        for _ in 0..3 {
            key(&mut rt, KeyCode::Char('c'));
        }
        key(&mut rt, KeyCode::Char('E'));
        // The track `e` queued above moves up next; the other two are added.
        assert_eq!(rt.app.queue.items.len(), 4, "{:?}", titles(&rt));
        assert_eq!(
            rt.app.status.as_deref(),
            Some("Added 2 songs up next · moved 1 up next")
        );
        assert_eq!(rt.app.queue.current, Some(0));
        let names: Vec<_> = rt.app.queue.items[1..]
            .iter()
            .map(|t| t.path.strip_prefix(t.path.parent().unwrap()).unwrap())
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["2.wav", "10.wav", "1.wav"], "playlist order");
    }

    /// Text of the 8-cell volume field and of the whole screen, at `vol_rect`.
    fn vol_at(app: &App, w: u16, h: u16) -> (String, String) {
        use ratatui::{Terminal, backend::TestBackend};
        let theme = crate::ui::theme::Theme::by_name("aura");
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| crate::ui::draw_with_theme(f, app, &theme))
            .unwrap();
        let buf = term.backend().buffer();
        let v = crate::ui::vol_rect(*buf.area());
        // One blank cell on the left: nothing runs into the readout.
        let field = (v.x - 1..v.right())
            .map(|x| buf[(x, v.y)].symbol())
            .collect();
        let all = (0..h)
            .map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        (field, all)
    }

    #[test]
    fn volume_stays_in_one_spot_on_every_screen() {
        let screens: [(&str, Panel, bool, bool); 6] = [
            ("listening", Panel::Listening, false, false),
            ("queue", Panel::Queue, false, false),
            ("library", Panel::Library, false, false),
            ("search", Panel::Library, true, false),
            ("visualizer", Panel::Visualizer, false, false),
            ("fullscreen", Panel::Listening, false, true),
        ];
        for (name, focus, search, fs) in screens {
            for (w, h) in [(110, 32), (80, 24), (60, 20), (50, 15)] {
                let mut rt = queued(12, 2);
                rt.app.focus = focus;
                rt.app.fullscreen = fs;
                rt.app.library.search = search.then(String::new);
                rt.app.status = Some("A status long enough to reach the volume readout".into());
                let ctx = format!("{name} {w}x{h}");
                let check = |rt: &Runtime, want: &str, step: &str| {
                    let (field, all) = vol_at(&rt.app, w, h);
                    assert_eq!(field, format!(" {want:<8}"), "{ctx} {step}:\n{all}");
                    assert_eq!(all.matches("VOL").count(), 1, "{ctx} {step}:\n{all}");
                    assert!(!all.contains("Vol "), "{ctx} {step}:\n{all}");
                };
                check(&rt, "VOL 70%", "start");
                for (action, want) in [
                    (Action::VolumeBy(5), "VOL 75%"),
                    (Action::VolumeBy(-5), "VOL 70%"),
                    (Action::ToggleMute, "VOL MUTE"),
                    (Action::ToggleMute, "VOL 70%"),
                ] {
                    rt.handle_action(action);
                    check(&rt, want, &format!("{action:?}"));
                }
                for (v, want) in [(5, "VOL 5%"), (100, "VOL 100%")] {
                    rt.app.config.volume = v;
                    check(&rt, want, want);
                }
            }
        }
    }

    #[test]
    fn search_typing_keeps_plus_minus_and_shows_volume() {
        let mut rt = queued(3, 0);
        rt.app.focus = Panel::Library;
        key(&mut rt, KeyCode::Char('/'));
        for c in "a+-".chars() {
            key(&mut rt, KeyCode::Char(c));
        }
        assert_eq!(rt.app.library.search.as_deref(), Some("a+-"));
        assert_eq!(rt.app.config.volume, 70);
        assert_eq!(vol_at(&rt.app, 80, 24).0, " VOL 70% ");
    }
}
