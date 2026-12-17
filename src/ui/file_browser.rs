//! Internal terminal file browser (tui-owned). Public API is the lead contract.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crossterm::event::KeyEvent;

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
    /// Same, but replace the queue and start playing.
    Replace(Vec<PathBuf>),
}

#[derive(Clone, Debug)]
pub struct FileBrowser {
    pub cwd: PathBuf,
    pub entries: Vec<Entry>,
    pub cursor: usize,
    pub selected: BTreeSet<PathBuf>,
    pub show_hidden: bool,
    /// Incremental name filter (active while `filtering`).
    pub filter: String,
    pub filtering: bool,
    /// Last listing error (permission denied etc.), shown in the UI.
    pub error: Option<String>,
}

impl FileBrowser {
    pub fn new(start: PathBuf, show_hidden: bool) -> Self {
        Self {
            cwd: start,
            entries: Vec::new(),
            cursor: 0,
            selected: BTreeSet::new(),
            show_hidden,
            filter: String::new(),
            filtering: false,
            error: None,
        }
    }

    pub fn handle_key(&mut self, key: &KeyEvent) -> BrowserOutcome {
        let _ = key;
        BrowserOutcome::None
    }
}
