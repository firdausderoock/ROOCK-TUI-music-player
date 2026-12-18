//! Command line.

use std::path::PathBuf;

use clap::Parser;

use crate::types::VisMode;

#[derive(Debug, Parser, Default)]
#[command(
    name = "roock",
    version,
    author = "deroock",
    about = "ROOCK — Rust Offline Orchestrated Console Kit. Your music. Your terminal. Your rules."
)]
pub struct Cli {
    /// Audio files and/or folders to queue.
    pub paths: Vec<PathBuf>,
    /// Folder to queue (non-recursive unless --recursive).
    #[arg(short, long)]
    pub directory: Option<PathBuf>,
    /// Scan folders recursively.
    #[arg(short, long)]
    pub recursive: bool,
    /// Theme: aura (default), cyberpunk, matrix, dracula, sunset, monochrome, nord, gruvbox,
    /// gruvbox-light, catppuccin-mocha/-macchiato/-frappe/-latte (`catppuccin` = mocha).
    #[arg(short, long)]
    pub theme: Option<String>,
    /// Initial visualizer.
    #[arg(short, long, value_enum)]
    pub visualizer: Option<VisMode>,
    /// Queue but do not start playback.
    #[arg(long)]
    pub no_autoplay: bool,
    /// Output device for this run (name or part of it). Set `output_device` in config to persist.
    #[arg(long)]
    pub device: Option<String>,
    /// Print available output devices and exit.
    #[arg(long)]
    pub list_devices: bool,
}
