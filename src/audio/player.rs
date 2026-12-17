//! Engine thread: transport state machine (audio-owned).

use super::AudioHandle;
use super::buffer::TapWriter;

pub fn start(tap: TapWriter) -> anyhow::Result<AudioHandle> {
    let _ = tap;
    anyhow::bail!("audio engine not implemented")
}
