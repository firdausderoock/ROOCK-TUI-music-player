//! DSP worker (dsp-owned). Public API below is the lead contract.

use std::sync::{Arc, Mutex};

use crate::audio::buffer::TapReader;
use crate::types::VisualizerSnapshot;

#[derive(Clone, Debug, PartialEq)]
pub struct DspConfig {
    /// Power of two, 512..=16384. Default 4096.
    pub fft_size: usize,
    /// Log-spaced bands, default 64.
    pub bands: usize,
    /// Analysis rate, 15..=60. Default 30.
    pub fps: u32,
    /// Smoothing coefficients 0..1 (higher = faster).
    pub attack: f32,
    pub release: f32,
    /// Gain multiplier applied before normalization, default 1.0.
    pub sensitivity: f32,
    /// Waterfall history rows.
    pub waterfall_rows: usize,
    /// Samples per channel in `wave_left/right`.
    pub waveform_len: usize,
}

impl Default for DspConfig {
    fn default() -> Self {
        Self {
            fft_size: 4096,
            bands: 64,
            fps: 30,
            attack: 0.6,
            release: 0.15,
            sensitivity: 1.0,
            waterfall_rows: 64,
            waveform_len: 1024,
        }
    }
}

pub struct DspHandle {
    pub latest: Arc<Mutex<VisualizerSnapshot>>,
}

impl DspHandle {
    pub fn snapshot(&self) -> VisualizerSnapshot {
        self.latest.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

/// Spawn the DSP worker thread reading from `tap`.
pub fn spawn(tap: TapReader, cfg: DspConfig) -> DspHandle {
    let _ = (tap, cfg);
    todo!("dsp agent")
}
