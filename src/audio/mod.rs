//! Audio engine (audio-owned, except `buffer.rs` and the public API below which are lead contracts).
//!
//! Architecture: one persistent native output stream (cpal) at the device's default config.
//! A decoder thread (symphonia) decodes, converts to stereo f32, resamples to the device rate and
//! pushes into a bounded SPSC ring consumed by the output callback. The callback applies volume,
//! writes the device buffer, copies the same PCM into the `TapWriter`, and advances the played-frame
//! counter so position reflects audible playback, not decoder read-ahead.

pub mod buffer;
pub mod decoder;
pub mod output;
pub mod player;
pub mod queue;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use crate::types::{AudioCommand, AudioEvent};

/// Lock-free status readable by the UI every frame.
#[derive(Debug, Default)]
pub struct SharedStatus {
    /// Audible position of the current track in milliseconds.
    pub position_ms: AtomicU64,
    /// Generation of the currently loaded track (incremented on every Load).
    pub generation: AtomicU64,
}

impl SharedStatus {
    pub fn position(&self) -> Duration {
        Duration::from_millis(self.position_ms.load(Ordering::Relaxed))
    }
}

pub struct AudioHandle {
    pub commands: Sender<AudioCommand>,
    pub events: Receiver<AudioEvent>,
    pub status: Arc<SharedStatus>,
}

impl AudioHandle {
    /// Send, ignoring a dead engine (errors surface through `events`).
    pub fn send(&self, cmd: AudioCommand) {
        let _ = self.commands.send(cmd);
    }
}

/// Start the engine on `device` (name substring) or the default output device. Errors when no
/// usable device exists; the app then runs without audio. `tap` receives a copy of all PCM sent
/// to the device.
pub fn start(tap: buffer::TapWriter, device: Option<String>) -> anyhow::Result<AudioHandle> {
    player::start(tap, device)
}

pub use output::list_devices;
