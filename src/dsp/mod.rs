//! DSP worker (dsp-owned). Public API below is the lead contract.
//!
//! Visualization latency ≈ window/2 (fft_size/2 samples; 4096 @ 48 kHz ≈ 43 ms),
//! plus up to one DSP tick (1/fps), one UI frame and one device buffer (the tap is
//! written in the callback that feeds the device). Attack smoothing adds ~1–2 frames.

pub mod analyzer;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::audio::buffer::TapReader;
use crate::types::VisualizerSnapshot;
pub use analyzer::{Analyzer, band_edges, band_index};

/// No fresh PCM for this long ⇒ `active = false` and levels decay.
const IDLE_AFTER: Duration = Duration::from_millis(150);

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
    stop: Arc<AtomicBool>,
}

impl DspHandle {
    pub fn snapshot(&self) -> VisualizerSnapshot {
        self.latest.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

impl Drop for DspHandle {
    /// Signals the worker; it exits within one tick (not joined, so drop never blocks).
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Spawn the DSP worker thread reading from `tap`.
pub fn spawn(tap: TapReader, cfg: DspConfig) -> DspHandle {
    let latest = Arc::new(Mutex::new(VisualizerSnapshot::default()));
    let stop = Arc::new(AtomicBool::new(false));
    let (l, s) = (latest.clone(), stop.clone());
    let cfg = analyzer::sanitize(&cfg);
    if let Err(e) = thread::Builder::new()
        .name("roock-dsp".into())
        .spawn(move || run(tap, &cfg, &l, &s))
    {
        tracing::error!("dsp thread spawn failed: {e}");
    }
    DspHandle { latest, stop }
}

fn publish(latest: &Mutex<VisualizerSnapshot>, snap: &VisualizerSnapshot) {
    // UI only clones under this lock; clone_from reuses the Vec allocations.
    latest
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone_from(snap);
}

fn run(mut tap: TapReader, cfg: &DspConfig, latest: &Mutex<VisualizerSnapshot>, stop: &AtomicBool) {
    let tick = Duration::from_secs_f64(1.0 / f64::from(cfg.fps));
    let mut pcm = Vec::with_capacity(96_000);
    let mut an: Option<Analyzer> = None;
    let mut last_pcm: Option<Instant> = None;
    let mut next = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        pcm.clear();
        tap.read_into(&mut pcm);
        let now = Instant::now();
        let sr = tap.sample_rate();
        if sr == 0 {
            // No device yet: inactive default snapshot.
            if an.take().is_some() {
                publish(latest, &VisualizerSnapshot::default());
            }
        } else {
            if an.as_ref().is_some_and(|a| a.sample_rate() != sr) {
                an = None;
            }
            let a = an.get_or_insert_with(|| Analyzer::new(cfg, sr));
            // ponytail: samples drained this tick may include up to one tick of the old
            // generation's tail; the tap has no per-sample tag. Exact cut needs a tap marker.
            let g = tap.generation();
            if g != a.generation {
                a.reset();
                a.generation = g;
            }
            if !pcm.is_empty() {
                a.push(&pcm);
                last_pcm = Some(now);
            }
            let active = last_pcm.is_some_and(|t| now - t < IDLE_AFTER);
            if active || !a.is_idle() {
                publish(latest, a.analyze(active));
            }
        }
        next += tick;
        let now = Instant::now();
        if next > now {
            thread::sleep(next - now);
        } else {
            next = now; // fell behind: no burst catch-up
        }
    }
}

#[cfg(test)]
mod tests {
    use super::analyzer::tests::stereo_sine;
    use super::*;
    use crate::audio::buffer::{TapWriter, pcm_tap};

    /// Feed `secs` of real-time sine into the tap in 10 ms chunks.
    fn feed(w: &mut TapWriter, fl: f32, fr: f32, g: u64, secs: f32) {
        let chunk = 480;
        for i in 0..(secs * 100.0) as usize {
            w.write(&stereo_sine(48_000, chunk, fl, fr, i * chunk), g);
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn argmax(v: &[f32]) -> usize {
        (0..v.len()).max_by(|&a, &b| v[a].total_cmp(&v[b])).unwrap()
    }

    #[test]
    fn worker_end_to_end() {
        for fft_size in [4096, 1024, 8192] {
            let (mut w, r) = pcm_tap(48_000);
            let h = spawn(
                r,
                DspConfig {
                    fft_size,
                    ..Default::default()
                },
            );
            thread::sleep(Duration::from_millis(80));
            assert!(!h.snapshot().active, "no device rate yet");
            w.shared.sample_rate.store(48_000, Ordering::Relaxed);

            feed(&mut w, 1000.0, 1000.0, 1, 0.3);
            let s = h.snapshot();
            assert!(s.active && s.generation == 1 && s.sample_rate == 48_000);
            let e = &s.band_edges_hz;
            assert_eq!(argmax(&s.bands), band_index(e, 1000.0), "n={fft_size}");

            // track change: new generation, different tones, no stale 1 kHz peak.
            feed(&mut w, 440.0, 5000.0, 2, 0.3);
            let s = h.snapshot();
            assert_eq!(s.generation, 2);
            assert_eq!(argmax(&s.bands_left), band_index(e, 440.0));
            assert_eq!(argmax(&s.bands_right), band_index(e, 5000.0));
            assert!(s.bands_left[band_index(e, 1000.0)] < s.bands_left[band_index(e, 440.0)]);
            assert!(s.waterfall.len() <= 64);

            // stop feeding: goes inactive and decays.
            thread::sleep(Duration::from_millis(600));
            let s = h.snapshot();
            assert!(!s.active);
            assert!(s.bands.iter().all(|&v| v < 0.3), "{:?}", s.bands);
        }
    }

    #[test]
    fn worker_exits_on_drop() {
        let (_w, r) = pcm_tap(1024);
        let h = spawn(r, DspConfig::default());
        let weak = Arc::downgrade(&h.latest);
        drop(h);
        thread::sleep(Duration::from_millis(200));
        assert!(weak.upgrade().is_none(), "worker still holds the snapshot");
    }
}
