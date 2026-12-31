//! Internal terminal file browser. Public API is the stable interface.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::theme::Theme;
use super::widgets::{centered, fit, fit_left, human_size, overlay, width};
use crate::types::is_audio_path;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub size: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserOutcome {
    None,
    Close,
    /// Files and/or directories to append to the queue (dirs are scanned recursively by the app).
    Enqueue(Vec<PathBuf>),
    /// Same, inserted after the current track.
    PlayNext(Vec<PathBuf>),
    /// Same, but replace the queue and start playing.
    Replace(Vec<PathBuf>),
    /// Files and/or directories to add to a playlist (dirs scanned recursively by the app).
    AddToPlaylist(Vec<PathBuf>),
}

#[derive(Clone, Debug)]
pub struct FileBrowser {
    /// Empty path = Windows drive list pseudo-root.
    pub cwd: PathBuf,
    pub entries: Vec<Entry>,
    /// Index into `visible()`.
    pub cursor: usize,
    pub selected: BTreeSet<PathBuf>,
    pub show_hidden: bool,
    /// Incremental name filter (active while `filtering`).
    pub filter: String,
    pub filtering: bool,
    /// Last listing error (permission denied etc.), shown in the UI.
    pub error: Option<String>,
}

const PAGE: usize = 10;

impl FileBrowser {
    /// Lists `start`; if it can't be read, falls back to the nearest readable ancestor
    /// (then the current dir) and keeps the error for display.
    pub fn new(start: PathBuf, show_hidden: bool) -> Self {
        let mut b = Self {
            cwd: start.clone(),
            entries: Vec::new(),
            cursor: 0,
            selected: BTreeSet::new(),
            show_hidden,
            filter: String::new(),
            filtering: false,
            error: None,
        };
        b.refresh();
        if let Some(err) = b.error.clone() {
            let fallback = start
                .ancestors()
                .skip(1)
                .map(Path::to_path_buf)
                .chain(std::env::current_dir().ok())
                .find(|p| !p.as_os_str().is_empty() && list_dir(p, show_hidden).is_ok());
            if let Some(p) = fallback {
                b.cwd = p;
                b.refresh();
                b.error = Some(err);
            }
        }
        b
    }

    /// Re-read `cwd`. On error sets `error` and keeps the previous listing.
    pub fn refresh(&mut self) {
        let res = if self.cwd.as_os_str().is_empty() {
            Ok(list_drives())
        } else {
            list_dir(&self.cwd, self.show_hidden)
        };
        match res {
            Ok(entries) => {
                self.entries = entries;
                self.error = None;
            }
            Err(e) => self.error = Some(format!("{}: {e}", self.cwd.display())),
        }
        self.clamp_cursor();
    }

    /// Entries matching the filter (case-insensitive); `..` always stays.
    pub fn visible(&self) -> Vec<&Entry> {
        let f = self.filter.to_lowercase();
        self.entries
            .iter()
            .filter(|e| f.is_empty() || e.name == ".." || e.name.to_lowercase().contains(&f))
            .collect()
    }

    pub fn current(&self) -> Option<&Entry> {
        self.visible().get(self.cursor).copied()
    }

    fn clamp_cursor(&mut self) {
        self.cursor = self.cursor.min(self.visible().len().saturating_sub(1));
    }

    /// Change directory; on failure keep the old listing and report the error.
    pub fn navigate(&mut self, dir: PathBuf, focus: Option<&Path>) {
        let res = if dir.as_os_str().is_empty() {
            Ok(list_drives())
        } else {
            list_dir(&dir, self.show_hidden)
        };
        match res {
            Ok(entries) => {
                self.cwd = dir;
                self.entries = entries;
                self.error = None;
                self.filter.clear();
                self.filtering = false;
                self.cursor = focus
                    .and_then(|f| self.entries.iter().position(|e| e.path == f))
                    .unwrap_or(0);
            }
            Err(e) => self.error = Some(format!("{}: {e}", dir.display())),
        }
    }

    pub fn go_parent(&mut self) {
        if let Some(p) = parent_of(&self.cwd) {
            let from = self.cwd.clone();
            self.navigate(p, Some(&from));
        }
    }

    fn move_by(&mut self, d: isize) {
        let n = self.visible().len();
        if n == 0 {
            return;
        }
        self.cursor = self.cursor.saturating_add_signed(d).min(n - 1);
    }

    /// Selected paths (on-screen order, then selections from other folders), or the cursor
    /// entry when nothing is selected (never `..`).
    fn targets(&self) -> Vec<PathBuf> {
        if !self.selected.is_empty() {
            let mut out: Vec<PathBuf> = self
                .entries
                .iter()
                .filter(|e| self.selected.contains(&e.path))
                .map(|e| e.path.clone())
                .collect();
            let here: BTreeSet<&PathBuf> = out.iter().collect();
            let rest: Vec<PathBuf> = self
                .selected
                .iter()
                .filter(|p| !here.contains(p))
                .cloned()
                .collect();
            out.extend(rest);
            return out;
        }
        self.current()
            .filter(|e| e.name != "..")
            .map(|e| vec![e.path.clone()])
            .unwrap_or_default()
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> BrowserOutcome {
        if key.kind == KeyEventKind::Release {
            return BrowserOutcome::None;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if self.filtering {
            match key.code {
                KeyCode::Esc => {
                    self.filtering = false;
                    self.filter.clear();
                }
                KeyCode::Enter => self.filtering = false,
                KeyCode::Backspace => {
                    self.filter.pop();
                }
                KeyCode::Up => self.move_by(-1),
                KeyCode::Down => self.move_by(1),
                KeyCode::Char(c) if !ctrl => {
                    self.filter.push(c);
                    self.cursor = 0;
                }
                _ => {}
            }
            self.clamp_cursor();
            return BrowserOutcome::None;
        }
        match key.code {
            KeyCode::Char('a') if ctrl => self.select_all(),
            KeyCode::Up | KeyCode::Char('k') => self.move_by(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_by(1),
            KeyCode::PageUp => self.move_by(-(PAGE as isize)),
            KeyCode::PageDown => self.move_by(PAGE as isize),
            KeyCode::Home | KeyCode::Char('g') => self.cursor = 0,
            KeyCode::End | KeyCode::Char('G') => self.move_by(isize::MAX),
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                let Some(e) = self.current().cloned() else {
                    return BrowserOutcome::None;
                };
                if e.is_dir {
                    if e.name == ".." {
                        self.go_parent();
                    } else {
                        self.navigate(e.path, None);
                    }
                } else if key.code == KeyCode::Enter {
                    let t = self.targets();
                    self.selected.clear();
                    return BrowserOutcome::Replace(t);
                }
            }
            KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h') => self.go_parent(),
            KeyCode::Char('~') => {
                if let Some(h) = std::env::home_dir() {
                    self.navigate(h, None);
                }
            }
            KeyCode::Char('\\') => self.navigate(root_of(&self.cwd), None),
            KeyCode::Char(' ') => {
                if let Some(e) = self.current().filter(|e| e.name != "..") {
                    let p = e.path.clone();
                    if !self.selected.remove(&p) {
                        self.selected.insert(p);
                    }
                    self.move_by(1);
                }
            }
            KeyCode::Char('a') => {
                let t = self.targets();
                self.selected.clear();
                if !t.is_empty() {
                    return BrowserOutcome::Enqueue(t);
                }
            }
            KeyCode::Char('e' | 'E') => {
                let t = self.targets();
                self.selected.clear();
                if !t.is_empty() {
                    return BrowserOutcome::PlayNext(t);
                }
            }
            KeyCode::Char('p') => {
                let t = self.targets();
                if !t.is_empty() {
                    self.selected.clear();
                    return BrowserOutcome::AddToPlaylist(t);
                }
            }
            KeyCode::Char('A') => self.select_all(),
            KeyCode::Char('.') => {
                let keep = self.current().map(|e| e.path.clone());
                self.show_hidden = !self.show_hidden;
                self.refresh();
                if let Some(i) = keep.and_then(|k| self.visible().iter().position(|e| e.path == k))
                {
                    self.cursor = i;
                }
            }
            KeyCode::Char('/') => {
                self.filtering = true;
            }
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('o') | KeyCode::Char('O') => {
                return BrowserOutcome::Close;
            }
            _ => {}
        }
        BrowserOutcome::None
    }

    /// Select all visible files; if they're all selected already, clear the selection.
    fn select_all(&mut self) {
        let files: Vec<PathBuf> = self
            .visible()
            .iter()
            .filter(|e| !e.is_dir)
            .map(|e| e.path.clone())
            .collect();
        if !files.is_empty() && files.iter().all(|f| self.selected.contains(f)) {
            self.selected.clear();
        } else {
            self.selected.extend(files);
        }
    }
}

fn parent_of(dir: &Path) -> Option<PathBuf> {
    if dir.as_os_str().is_empty() {
        return None;
    }
    match dir.parent() {
        Some(p) if !p.as_os_str().is_empty() => Some(p.to_path_buf()),
        // At a filesystem root: Windows goes up to the drive list.
        _ if cfg!(windows) => Some(PathBuf::new()),
        _ => None,
    }
}

fn root_of(dir: &Path) -> PathBuf {
    if cfg!(windows) {
        // Already at a drive root (or the drive list) → drive list.
        if dir.parent().is_none() {
            return PathBuf::new();
        }
        dir.ancestors()
            .last()
            .map(Path::to_path_buf)
            .unwrap_or_default()
    } else {
        PathBuf::from("/")
    }
}

#[cfg(windows)]
fn list_drives() -> Vec<Entry> {
    (b'A'..=b'Z')
        .map(|c| format!("{}:\\", c as char))
        .filter(|d| Path::new(d).exists())
        .map(|d| Entry {
            name: d.clone(),
            path: PathBuf::from(d),
            is_dir: true,
            size: None,
        })
        .collect()
}

#[cfg(not(windows))]
fn list_drives() -> Vec<Entry> {
    vec![Entry {
        path: PathBuf::from("/"),
        name: "/".into(),
        is_dir: true,
        size: None,
    }]
}

/// One `read_dir` pass; at most one metadata call per entry (symlinks followed).
fn list_dir(dir: &Path, show_hidden: bool) -> std::io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for de in std::fs::read_dir(dir)? {
        let Ok(de) = de else { continue };
        let name = de.file_name().to_string_lossy().into_owned();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let path = de.path();
        let Ok(ft) = de.file_type() else { continue };
        let (is_dir, size) = if ft.is_symlink() {
            match std::fs::metadata(&path) {
                Ok(m) if m.is_dir() => (true, None),
                Ok(m) => (false, Some(m.len())),
                Err(_) => (false, Some(0)), // broken link
            }
        } else if ft.is_dir() {
            (true, None)
        } else {
            (false, None)
        };
        if !is_dir && !is_audio_path(&path) {
            continue;
        }
        let size = match (is_dir, size) {
            (true, _) => None,
            (false, Some(s)) => Some(s),
            (false, None) => Some(de.metadata().map(|m| m.len()).unwrap_or(0)),
        };
        out.push(Entry {
            path,
            name,
            is_dir,
            size,
        });
    }
    out.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase(), e.name.clone()));
    if let Some(p) = parent_of(dir) {
        out.insert(
            0,
            Entry {
                path: p,
                name: "..".into(),
                is_dir: true,
                size: None,
            },
        );
    }
    Ok(out)
}

/// Modal overlay covering most of `area`.
pub fn render(frame: &mut Frame, area: Rect, b: &FileBrowser, theme: &Theme) {
    let pop = centered(
        area,
        area.width.saturating_sub(4).max(area.width.min(20)),
        area.height.saturating_sub(2).max(area.height.min(5)),
    );
    if pop.width < 4 || pop.height < 3 {
        return;
    }
    let shown = if b.cwd.as_os_str().is_empty() {
        "Drives".to_string()
    } else {
        b.cwd.display().to_string()
    };
    let title_room = (pop.width as usize).saturating_sub(12);
    let path = format!("{} ", fit_left(&shown, title_room));
    let title = [
        (" OPEN ", theme.bold(theme.accent)),
        (path.as_str(), theme.fg(theme.fg)),
    ];
    let inner = overlay(frame.buffer_mut(), pop, &title, theme);
    if inner.is_empty() {
        return;
    }
    let w = inner.width as usize;
    let mut lines: Vec<Line> = Vec::new();
    if b.filtering || !b.filter.is_empty() {
        let cursor = if b.filtering { "▏" } else { "" };
        lines.push(Line::from(vec![
            Span::styled(" / ", theme.bold(theme.accent)),
            Span::styled(
                fit_left(&format!("{}{cursor}", b.filter), w.saturating_sub(3)),
                theme.fg(theme.fg),
            ),
        ]));
    }
    if let Some(e) = &b.error {
        lines.push(Line::styled(
            fit(&format!(" ⚠ {e}"), w),
            theme.fg(theme.warning),
        ));
    }
    let footer_h = 1usize;
    let list_h = (inner.height as usize).saturating_sub(lines.len() + footer_h);
    let vis = b.visible();
    let off = if list_h == 0 {
        0
    } else {
        b.cursor.saturating_sub(list_h - 1)
    };
    if vis.is_empty() && list_h > 0 {
        lines.push(Line::styled(
            "   (no folders or audio files here)",
            theme.fg(theme.dim),
        ));
    }
    for (i, e) in vis.iter().enumerate().skip(off).take(list_h) {
        let sel = b.selected.contains(&e.path);
        let mark = if sel { "● " } else { "  " };
        let icon = if e.is_dir { "▸ " } else { "♪ " };
        let size = e.size.map(human_size).unwrap_or_default();
        let name_w = w.saturating_sub(4 + width(&size) + 2);
        let name = fit(&e.name, name_w);
        let pad = w.saturating_sub(4 + width(&name) + width(&size) + 1);
        let base = if i == b.cursor {
            theme.highlight()
        } else if sel {
            theme.bold(theme.accent)
        } else if e.is_dir {
            theme.fg(theme.accent2).add_modifier(Modifier::BOLD)
        } else {
            theme.fg(theme.fg)
        };
        lines.push(
            Line::from(vec![
                Span::raw(mark),
                Span::raw(icon),
                Span::raw(name),
                Span::raw(" ".repeat(pad)),
                Span::styled(
                    size,
                    if i == b.cursor {
                        base
                    } else {
                        theme.fg(theme.dim)
                    },
                ),
            ])
            .style(base),
        );
    }
    frame.render_widget(Paragraph::new(lines), inner);
    // Footer hints + selection count.
    let count = format!(" {} selected ", b.selected.len());
    let hints = "[Enter] Play/Open [Space] Select [a] Enqueue [e] Play next [p] Playlist [A] All [.] Hidden [/] Filter [~] Home [Esc] Close";
    // §4.8: 1-cell pad on each side; the count's trailing space is the right pad.
    let hint_w = w.saturating_sub(1 + width(&count));
    let footer = Line::from(vec![
        Span::styled(
            format!(" {:<hint_w$}", fit(hints, hint_w)),
            theme.fg(theme.dim),
        ),
        Span::styled(count, theme.fg(theme.accent2)),
    ]);
    let fy = inner.bottom().saturating_sub(1);
    if inner.height > 0 {
        frame.render_widget(
            Paragraph::new(footer),
            Rect {
                y: fy,
                height: 1,
                ..inner
            },
        );
    }
}
