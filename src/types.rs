//! Shared contracts.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Extensions ROOCK opens. Only formats verified by `tests/codecs.rs` belong here.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "ogg", "oga", "opus", "aac", "m4a", "aif", "aiff", "aifc",
];

pub fn is_audio_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackInfo {
    pub path: PathBuf,
    /// Tag title, or the file stem when untagged. Never fabricated.
    pub title: String,
    /// `title` is the file-stem fallback, not a tag. Untagged titles never count as duplicates.
    pub title_from_file: bool,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_no: Option<u32>,
    pub disc_no: Option<u32>,
    pub year: Option<i32>,
    pub genre: Option<String>,
    pub duration: Option<Duration>,
    pub codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub bitrate_kbps: Option<u32>,
    pub channels: Option<u16>,
    pub size: u64,
    pub has_cover: bool,
}

impl TrackInfo {
    /// Filename-only fallback; no tag reading.
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let title = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        Self {
            path,
            title,
            title_from_file: true,
            size,
            ..Default::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlayState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepeatMode {
    #[default]
    Off,
    One,
    All,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    serde::Serialize,
    serde::Deserialize,
    clap::ValueEnum,
)]
#[serde(rename_all = "lowercase")]
pub enum VisMode {
    #[default]
    Orbit,
    Spectrum,
    Waveform,
    Mirror,
    Circular,
    Oscilloscope,
    Waterfall,
}

impl VisMode {
    pub const ALL: [VisMode; 7] = [
        Self::Orbit,
        Self::Spectrum,
        Self::Waveform,
        Self::Mirror,
        Self::Circular,
        Self::Oscilloscope,
        Self::Waterfall,
    ];
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Orbit => "ORBIT",
            Self::Spectrum => "SPECTRUM",
            Self::Waveform => "STEREO WAVEFORM",
            Self::Mirror => "MIRRORED SPECTRUM",
            Self::Circular => "CIRCULAR SPECTRUM",
            Self::Oscilloscope => "OSCILLOSCOPE",
            Self::Waterfall => "WATERFALL",
        }
    }
}

/// Cover art rendering style.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArtMode {
    /// Two pixels per cell with `▀` + fg/bg colors.
    #[default]
    HalfBlock,
    /// Colored ASCII luminance ramp.
    Ascii,
    /// Braille dots (2x4 per cell), colored by average.
    Braille,
    /// Full-cell colored blocks.
    Blocks,
    /// ASCII ramp without color.
    Mono,
    /// Never show covers; always the vinyl placeholder.
    Off,
}

impl ArtMode {
    pub const ALL: [ArtMode; 6] = [
        Self::HalfBlock,
        Self::Ascii,
        Self::Braille,
        Self::Blocks,
        Self::Mono,
        Self::Off,
    ];
    pub fn next(self) -> Self {
        let i = Self::ALL.iter().position(|m| *m == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// Decoded stream properties reported by the audio engine when a track starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StreamInfo {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub bit_depth: Option<u32>,
    pub duration: Option<Duration>,
}

/// Commands to the audio engine (audio owns transport).
#[derive(Clone, Debug, PartialEq)]
pub enum AudioCommand {
    /// Stop current track, bump generation, start decoding `path`.
    Load {
        path: PathBuf,
        start_paused: bool,
    },
    Play,
    Pause,
    TogglePause,
    Stop,
    /// Absolute seek.
    Seek(Duration),
    /// Relative seek in seconds (negative = back). Clamped to [0, duration].
    SeekBy(f64),
    /// 0.0..=1.0
    SetVolume(f32),
    SetMuted(bool),
    Shutdown,
}

/// Events from the audio engine. `generation` identifies the Load that produced them;
/// the app ignores events whose generation is stale.
#[derive(Clone, Debug, PartialEq)]
pub enum AudioEvent {
    Started {
        generation: u64,
        path: PathBuf,
        stream: StreamInfo,
    },
    /// Track played to its end (all samples were output). App advances the queue.
    Finished {
        generation: u64,
    },
    State(PlayState),
    Error {
        path: Option<PathBuf>,
        message: String,
    },
}

/// Data for visualizers, produced by the DSP worker from the actual playback PCM.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VisualizerSnapshot {
    pub generation: u64,
    pub sample_rate: u32,
    /// Smoothed, normalized 0..=1 log-spaced band levels (mono = mean of L/R).
    pub bands: Vec<f32>,
    pub bands_left: Vec<f32>,
    pub bands_right: Vec<f32>,
    /// Peak-hold per band, 0..=1.
    pub peaks: Vec<f32>,
    /// `bands.len() + 1` band edge frequencies in Hz.
    pub band_edges_hz: Vec<f32>,
    /// Latest time-domain samples, -1..=1, oldest first.
    pub wave_left: Vec<f32>,
    pub wave_right: Vec<f32>,
    /// Spectrogram history of `bands`, newest row first.
    pub waterfall: Vec<Vec<f32>>,
    /// Playback clock for Orbit, advanced only by non-silent PCM.
    pub orbit_seconds: f64,
    pub rms_left: f32,
    pub rms_right: f32,
    /// False when no fresh PCM arrived recently (paused/stopped/silence decay).
    pub active: bool,
}
