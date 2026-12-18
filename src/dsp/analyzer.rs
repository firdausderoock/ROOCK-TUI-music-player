//! Pure spectrum/waveform analysis: no threads, no I/O, no allocation after `new`
//! (except waterfall rows until `waterfall_rows` is reached).

use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use super::DspConfig;
use crate::types::VisualizerSnapshot;

/// dB mapped to level 0; 0 dBFS maps to 1.
const FLOOR_DB: f32 = -70.0;
const PEAK_HOLD_S: f32 = 0.5;
/// Peak fall acceleration, level units / s².
const PEAK_GRAVITY: f32 = 2.0;
/// Smoothed levels below this snap to 0 so idle detection terminates.
const ZERO_EPS: f32 = 1e-4;

/// Clamp untrusted config into the documented ranges.
pub fn sanitize(cfg: &DspConfig) -> DspConfig {
    DspConfig {
        fft_size: cfg.fft_size.clamp(512, 16384).next_power_of_two(),
        bands: cfg.bands.clamp(1, 512),
        fps: cfg.fps.clamp(15, 60),
        attack: cfg.attack.clamp(0.01, 1.0),
        release: cfg.release.clamp(0.01, 1.0),
        sensitivity: if cfg.sensitivity.is_finite() {
            cfg.sensitivity.max(0.0)
        } else {
            1.0
        },
        waterfall_rows: cfg.waterfall_rows.min(1024),
        waveform_len: cfg.waveform_len.min(16384),
    }
}

/// `bands + 1` log-spaced edges (Hz) from 20 Hz to min(20 kHz, Nyquist).
pub fn band_edges(bands: usize, sample_rate: u32) -> Vec<f32> {
    let lo = 20.0f32;
    let hi = (sample_rate as f32 / 2.0).min(20_000.0);
    let step = (hi / lo).ln() / bands as f32;
    let mut e: Vec<f32> = (0..=bands).map(|i| lo * (step * i as f32).exp()).collect();
    e[bands] = hi; // exact, no float overshoot
    e
}

/// Index of the band containing `hz` (clamped to the edge range).
pub fn band_index(edges: &[f32], hz: f32) -> usize {
    edges[1..edges.len() - 1].partition_point(|&e| e <= hz)
}

#[derive(Clone, Copy, Debug)]
enum Band {
    /// Max over FFT bins `lo..hi`.
    Bins(usize, usize),
    /// Band narrower than one bin: linear interpolation at this fractional bin.
    Interp(f32),
}

/// Fixed-size per-channel history; `pos` is the oldest sample.
struct Ring {
    buf: Vec<f32>,
    pos: usize,
}

impl Ring {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len],
            pos: 0,
        }
    }
    fn push(&mut self, x: f32) {
        self.buf[self.pos] = x;
        self.pos = (self.pos + 1) % self.buf.len();
    }
    /// Last `n` samples, oldest first.
    fn tail(&self, n: usize) -> impl Iterator<Item = f32> + '_ {
        let len = self.buf.len();
        (len - n..len).map(move |i| self.buf[(self.pos + i) % len])
    }
    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
    }
}

pub struct Analyzer {
    cfg: DspConfig,
    sample_rate: u32,
    /// Copied into every snapshot; the worker sets it from the tap.
    pub generation: u64,
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    /// 2 / Σwindow: a full-scale sine reads magnitude 1.0.
    norm: f32,
    ring: [Ring; 2],
    buf: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    mags: Vec<f32>,
    bins: Vec<Band>,
    target: Vec<f32>,
    peak_hold: Vec<f32>,
    peak_vel: Vec<f32>,
    /// No fresh samples since the last inactive frame; history is zeroed.
    silent: bool,
    /// Fully decayed; further `analyze(false)` calls would change nothing.
    idle: bool,
    snap: VisualizerSnapshot,
}

impl Analyzer {
    /// `sample_rate` must be > 0. `cfg` is sanitized here.
    pub fn new(cfg: &DspConfig, sample_rate: u32) -> Self {
        let cfg = sanitize(cfg);
        let n = cfg.fft_size;
        let fft = FftPlanner::new().plan_fft_forward(n);
        let window: Vec<f32> = (0..n)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (n - 1) as f32).cos())
            .collect();
        let norm = 2.0 / window.iter().sum::<f32>();
        let edges = band_edges(cfg.bands, sample_rate);
        let df = sample_rate as f32 / n as f32;
        let nyq_bin = n / 2;
        let bins = edges
            .windows(2)
            .map(|e| {
                let lo = ((e[0] / df).ceil() as usize).min(nyq_bin);
                let hi = ((e[1] / df).ceil() as usize).min(nyq_bin + 1);
                if hi > lo {
                    Band::Bins(lo, hi)
                } else {
                    // Skip DC: interpolate no lower than bin 1.
                    Band::Interp(((e[0] * e[1]).sqrt() / df).max(1.0))
                }
            })
            .collect();
        let b = cfg.bands;
        let w = cfg.waveform_len;
        let hist = n.max(w);
        let snap = VisualizerSnapshot {
            sample_rate,
            bands: vec![0.0; b],
            bands_left: vec![0.0; b],
            bands_right: vec![0.0; b],
            peaks: vec![0.0; b],
            band_edges_hz: edges,
            wave_left: vec![0.0; w],
            wave_right: vec![0.0; w],
            waterfall: Vec::with_capacity(cfg.waterfall_rows),
            ..Default::default()
        };
        Self {
            sample_rate,
            generation: 0,
            scratch: vec![Complex::default(); fft.get_inplace_scratch_len()],
            fft,
            window,
            norm,
            ring: [Ring::new(hist), Ring::new(hist)],
            buf: vec![Complex::default(); n],
            mags: vec![0.0; nyq_bin + 1],
            bins,
            target: vec![0.0; b],
            peak_hold: vec![0.0; b],
            peak_vel: vec![0.0; b],
            silent: true,
            idle: false,
            snap,
            cfg,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn config(&self) -> &DspConfig {
        &self.cfg
    }

    /// Append interleaved stereo samples (odd trailing sample ignored, non-finite → 0).
    pub fn push(&mut self, interleaved: &[f32]) {
        let frames = interleaved.len() / 2;
        if frames == 0 {
            return;
        }
        // Count input time, not UI ticks: dropped frames and repeated snapshots don't affect speed.
        if interleaved
            .iter()
            .any(|x| x.is_finite() && x.abs() > 0.0001)
        {
            self.snap.orbit_seconds += frames as f64 / f64::from(self.sample_rate);
        }
        let skip = frames.saturating_sub(self.ring[0].buf.len());
        for f in interleaved.as_chunks::<2>().0.iter().skip(skip) {
            for (r, &x) in self.ring.iter_mut().zip(f) {
                r.push(if x.is_finite() { x } else { 0.0 });
            }
        }
        self.silent = false;
        self.idle = false;
    }

    /// Clear history, smoothing, peaks and waterfall (track change / seek).
    pub fn reset(&mut self) {
        for r in &mut self.ring {
            r.clear();
        }
        let s = &mut self.snap;
        for v in [
            &mut s.bands,
            &mut s.bands_left,
            &mut s.bands_right,
            &mut s.peaks,
            &mut s.wave_left,
            &mut s.wave_right,
            &mut self.peak_hold,
            &mut self.peak_vel,
        ] {
            v.fill(0.0);
        }
        s.waterfall.clear();
        s.orbit_seconds = 0.0;
        s.rms_left = 0.0;
        s.rms_right = 0.0;
        s.active = false;
        self.silent = true;
        self.idle = false;
    }

    /// True once inactive and fully decayed: skipping `analyze(false)` loses nothing.
    pub fn is_idle(&self) -> bool {
        self.idle
    }

    /// Advance one frame (dt = 1/fps). `active == false` zeroes the history so levels
    /// fall via `release` and peaks via gravity.
    pub fn analyze(&mut self, active: bool) -> &VisualizerSnapshot {
        if !active && !self.silent {
            for r in &mut self.ring {
                r.clear();
            }
            self.silent = true;
        }
        let n = self.cfg.fft_size;
        let (attack, release) = (self.cfg.attack, self.cfg.release);
        let gain = self.norm * self.cfg.sensitivity;
        let dt = 1.0 / self.cfg.fps as f32;

        for ch in 0..2 {
            let ring = &self.ring[ch];
            let mut sq = 0.0f32;
            if self.silent {
                self.target.fill(0.0);
            } else {
                for ((c, x), w) in self.buf.iter_mut().zip(ring.tail(n)).zip(&self.window) {
                    sq += x * x;
                    *c = Complex::new(x * w, 0.0);
                }
                self.fft
                    .process_with_scratch(&mut self.buf, &mut self.scratch);
                for (m, c) in self.mags.iter_mut().zip(&self.buf) {
                    *m = c.norm() * gain;
                }
                let last = self.mags.len() - 1;
                for (t, b) in self.target.iter_mut().zip(&self.bins) {
                    let mag = match *b {
                        Band::Bins(lo, hi) => self.mags[lo..hi].iter().copied().fold(0.0, f32::max),
                        Band::Interp(x) => {
                            let k = (x as usize).min(last - 1);
                            let f = (x - k as f32).clamp(0.0, 1.0);
                            self.mags[k] * (1.0 - f) + self.mags[k + 1] * f
                        }
                    };
                    let db = 20.0 * mag.max(1e-10).log10();
                    *t = ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0);
                }
            }
            let (levels, rms, wave) = if ch == 0 {
                (
                    &mut self.snap.bands_left,
                    &mut self.snap.rms_left,
                    &mut self.snap.wave_left,
                )
            } else {
                (
                    &mut self.snap.bands_right,
                    &mut self.snap.rms_right,
                    &mut self.snap.wave_right,
                )
            };
            *rms = (sq / n as f32).sqrt();
            for (o, x) in wave.iter_mut().zip(ring.tail(self.cfg.waveform_len)) {
                *o = x.clamp(-1.0, 1.0);
            }
            for (s, &t) in levels.iter_mut().zip(&self.target) {
                *s += (t - *s) * if t > *s { attack } else { release };
                if *s < ZERO_EPS {
                    *s = 0.0;
                }
            }
        }

        let s = &mut self.snap;
        for i in 0..s.bands.len() {
            let v = (s.bands_left[i] + s.bands_right[i]) * 0.5;
            s.bands[i] = v;
            if v >= s.peaks[i] {
                s.peaks[i] = v;
                self.peak_hold[i] = PEAK_HOLD_S;
                self.peak_vel[i] = 0.0;
            } else if self.peak_hold[i] > 0.0 {
                self.peak_hold[i] -= dt;
            } else {
                self.peak_vel[i] += PEAK_GRAVITY * dt;
                s.peaks[i] = (s.peaks[i] - self.peak_vel[i] * dt).max(v);
            }
        }

        let row_zero = |r: &Vec<f32>| r.iter().all(|&x| x == 0.0);
        let rows = self.cfg.waterfall_rows;
        if rows > 0 && !(self.silent && s.waterfall.first().is_none_or(row_zero)) {
            let mut row = if s.waterfall.len() >= rows {
                s.waterfall.pop().unwrap_or_default()
            } else {
                Vec::with_capacity(s.bands.len())
            };
            row.clear();
            row.extend_from_slice(&s.bands);
            s.waterfall.insert(0, row);
        }

        s.active = active;
        s.generation = self.generation;
        self.idle = self.silent
            && row_zero(&s.bands)
            && row_zero(&s.peaks)
            && s.waterfall.first().is_none_or(row_zero);
        &self.snap
    }

    pub fn snapshot(&self) -> &VisualizerSnapshot {
        &self.snap
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Interleaved stereo sines at amplitude 0.5 (−6 dBFS), starting at frame `start`.
    pub fn stereo_sine(sr: u32, frames: usize, fl: f32, fr: f32, start: usize) -> Vec<f32> {
        let w = |f: f32, i: usize| (std::f32::consts::TAU * f * i as f32 / sr as f32).sin() * 0.5;
        (start..start + frames)
            .flat_map(|i| [w(fl, i), w(fr, i)])
            .collect()
    }

    fn argmax(v: &[f32]) -> usize {
        (0..v.len()).max_by(|&a, &b| v[a].total_cmp(&v[b])).unwrap()
    }

    fn run(an: &mut Analyzer, pcm: &[f32], frames: usize) {
        an.push(pcm);
        for _ in 0..frames {
            an.analyze(true);
        }
    }

    #[test]
    fn edges() {
        for (b, sr) in [
            (64, 48_000),
            (64, 22_050),
            (1, 44_100),
            (128, 96_000),
            (32, 8_000),
        ] {
            let e = band_edges(b, sr);
            assert_eq!(e.len(), b + 1);
            assert!(e[0] >= 20.0);
            assert!(e.windows(2).all(|w| w[1] > w[0]), "{e:?}");
            assert!(*e.last().unwrap() <= 20_000f32.min(sr as f32 / 2.0));
        }
        assert!(*band_edges(64, 22_050).last().unwrap() <= 11_025.0);
        let e = band_edges(64, 48_000);
        assert_eq!(
            band_index(&e, 1000.0),
            e.partition_point(|&x| x <= 1000.0) - 1
        );
        assert_eq!(band_index(&e, 5.0), 0);
        assert_eq!(band_index(&e, 30_000.0), 63);
    }

    #[test]
    fn mono_sine_1k() {
        let cfg = DspConfig::default();
        let mut an = Analyzer::new(&cfg, 48_000);
        run(&mut an, &stereo_sine(48_000, 8192, 1000.0, 1000.0, 0), 10);
        let s = an.snapshot();
        let k = band_index(&s.band_edges_hz, 1000.0);
        assert_eq!(argmax(&s.bands), k);
        assert!(s.bands[k] > 0.8, "{}", s.bands[k]);
        // far bands low (Hann sidelobes fall fast)
        assert!(
            s.bands[..band_index(&s.band_edges_hz, 200.0)]
                .iter()
                .all(|&v| v < 0.25)
        );
        assert!(
            s.bands[band_index(&s.band_edges_hz, 5000.0)..]
                .iter()
                .all(|&v| v < 0.25)
        );
        assert!((s.rms_left - 0.5 / 2f32.sqrt()).abs() < 0.01);
        assert_eq!(s.wave_left.len(), cfg.waveform_len);
        assert_eq!(s.waterfall.len(), 10);
        assert!(s.peaks[k] >= s.bands[k]);
        // no band empty: low narrow bands still produce finite values
        assert!(s.bands.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn stereo_separation() {
        let mut an = Analyzer::new(&DspConfig::default(), 48_000);
        run(&mut an, &stereo_sine(48_000, 8192, 440.0, 5000.0, 0), 10);
        let s = an.snapshot();
        let e = &s.band_edges_hz;
        assert_eq!(argmax(&s.bands_left), band_index(e, 440.0));
        assert_eq!(argmax(&s.bands_right), band_index(e, 5000.0));
        assert!(s.bands_left[band_index(e, 5000.0)] < 0.2);
        assert!(s.bands_right[band_index(e, 440.0)] < 0.2);
    }

    #[test]
    fn silence_and_decay() {
        let mut an = Analyzer::new(&DspConfig::default(), 48_000);
        run(&mut an, &vec![0.0; 8192], 3);
        assert!(an.snapshot().bands.iter().all(|&v| v < 1e-3));
        run(&mut an, &stereo_sine(48_000, 4096, 1000.0, 1000.0, 0), 3);
        assert!(an.snapshot().bands.iter().any(|&v| v > 0.5));
        let mut frames = 0;
        while !an.is_idle() {
            assert!(!an.analyze(false).active);
            frames += 1;
            assert!(frames < 600, "never decayed");
        }
        let s = an.snapshot();
        assert!(s.bands.iter().chain(&s.peaks).all(|&v| v == 0.0));
        assert_eq!(s.rms_left, 0.0);
        let rows = s.waterfall.len();
        an.analyze(false);
        assert_eq!(
            an.snapshot().waterfall.len(),
            rows,
            "idle must not grow waterfall"
        );
    }

    #[test]
    fn peak_hold_then_fall() {
        let mut an = Analyzer::new(&DspConfig::default(), 48_000);
        run(&mut an, &stereo_sine(48_000, 4096, 1000.0, 1000.0, 0), 5);
        let k = argmax(&an.snapshot().bands);
        let p0 = an.snapshot().peaks[k];
        an.analyze(false);
        an.analyze(false);
        let s = an.snapshot();
        assert_eq!(s.peaks[k], p0, "held");
        assert!(s.bands[k] < p0);
        for _ in 0..30 {
            an.analyze(false);
        }
        assert!(an.snapshot().peaks[k] < p0, "fell");
    }

    #[test]
    fn reset_clears() {
        let mut an = Analyzer::new(&DspConfig::default(), 48_000);
        run(&mut an, &stereo_sine(48_000, 4096, 1000.0, 1000.0, 0), 5);
        an.reset();
        let s = an.snapshot();
        assert!(s.waterfall.is_empty());
        assert!(
            s.bands
                .iter()
                .chain(&s.peaks)
                .chain(&s.wave_left)
                .all(|&v| v == 0.0)
        );
        an.analyze(true);
        assert!(
            an.snapshot().bands.iter().all(|&v| v == 0.0),
            "no stale window"
        );
    }

    #[test]
    fn fft_sizes_and_rates() {
        for (n, sr) in [
            (1024, 48_000),
            (8192, 48_000),
            (512, 44_100),
            (16384, 22_050),
        ] {
            let cfg = DspConfig {
                fft_size: n,
                ..Default::default()
            };
            let mut an = Analyzer::new(&cfg, sr);
            run(&mut an, &stereo_sine(sr, 16384, 1000.0, 1000.0, 0), 10);
            let s = an.snapshot();
            assert_eq!(
                argmax(&s.bands),
                band_index(&s.band_edges_hz, 1000.0),
                "n={n} sr={sr}"
            );
        }
    }

    #[test]
    fn sanitize_clamps() {
        let c = sanitize(&DspConfig {
            fft_size: 3000,
            bands: 0,
            fps: 1000,
            sensitivity: f32::NAN,
            ..Default::default()
        });
        assert_eq!(
            (c.fft_size, c.bands, c.fps, c.sensitivity),
            (4096, 1, 60, 1.0)
        );
    }
}
