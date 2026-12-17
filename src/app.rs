//! App state, event loop, integration (lead-owned). The `App` fields are the UI contract.

use std::time::Duration;

use crate::audio::queue::Queue;
use crate::cli::Cli;
use crate::config::Config;
use crate::types::{PlayState, StreamInfo, TrackInfo, VisMode, VisualizerSnapshot};
use crate::ui::file_browser::FileBrowser;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Queue,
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
    /// Transient one-line message (errors, scan results).
    pub status: Option<String>,
    /// (visited, found) while a scan runs.
    pub scanning: Option<(usize, usize)>,
    /// False when no output device could be opened.
    pub audio_ok: bool,
    pub should_quit: bool,
}

impl App {
    pub fn new(config: Config) -> Self {
        Self {
            vis_mode: config.visualizer,
            config,
            ..Default::default()
        }
    }
}

pub fn run(cli: Cli) -> anyhow::Result<()> {
    let _ = cli;
    anyhow::bail!("not implemented")
}
