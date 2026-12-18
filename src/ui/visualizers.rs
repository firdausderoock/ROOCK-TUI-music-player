//! Visualizer renderers. Draw only from the DSP snapshot (actual playback PCM); never synthesize data.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use super::theme::Theme;
use super::widgets::level;
use crate::types::{VisMode, VisualizerSnapshot};

// Full cells are ▇, not █: the 1/8 gap gives the segmented look (UI_SPEC §4.5).
const EIGHTHS: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '▇'];

/// `axis`: allow the spectrum frequency axis (compact layout turns it off).
pub fn render(
    buf: &mut Buffer,
    area: Rect,
    vis: &VisualizerSnapshot,
    mode: VisMode,
    theme: &Theme,
    axis: bool,
) {
    let area = area.intersection(*buf.area());
    if area.is_empty() {
        return;
    }
    match mode {
        VisMode::Orbit => orbit(buf, area, vis, theme),
        VisMode::Mirror => mirror(buf, area, vis, theme),
        VisMode::Waveform => waveform(buf, area, vis, theme),
        VisMode::Oscilloscope => oscilloscope(buf, area, vis, theme),
        VisMode::Circular => circular(buf, area, vis, theme),
        VisMode::Waterfall => waterfall(buf, area, vis, theme),
        VisMode::Spectrum => spectrum(buf, area, vis, theme, axis),
    }
}

fn put(buf: &mut Buffer, x: u16, y: u16, ch: char, fg: Color) {
    if let Some(c) = buf.cell_mut((x, y)) {
        c.set_char(ch).set_fg(fg);
    }
}

/// Orbit study 01: rotate a three-lobed centreline, then tilt the entire tube.
fn orbit(buf: &mut Buffer, area: Rect, vis: &VisualizerSnapshot, theme: &Theme) {
    use std::f32::consts::TAU;
    const RAMP: &[u8] = b".:~+*=ox%#@";
    let area = super::widgets::centered(area, 240, 120);
    let (w, h) = (area.width as usize, area.height as usize);
    let scale = (w as f32 / 2.3).min(h as f32 * 0.88);
    let t = vis.orbit_seconds as f32;
    let (b, a) = (0.77 + 0.18 * (t * 0.4).sin()).sin_cos();
    let peak = |bands: &[f32]| bands.iter().copied().map(level).fold(0., f32::max);
    let third = vis.bands.len() / 3;
    let energy = level((vis.rms_left + vis.rms_right) * 2.);
    let bass = peak(&vis.bands[..third]) * energy;
    let treble = peak(&vis.bands[2 * third..]) * energy;
    let tube = 0.31 + 0.04 * bass;
    let mut depth = vec![(f32::NEG_INFINITY, 0u8); w * h];
    // Sample densely enough to cover cell centres. Reuse the cross section for every longitude.
    let steps = (scale * 14.).clamp(96., 960.) as usize;
    let slices = (scale * 5.).clamp(32., 360.) as usize;
    let ring: Vec<_> = (0..slices)
        .map(|j| (TAU * j as f32 / slices as f32).sin_cos())
        .collect();
    for i in 0..steps {
        let u = TAU * i as f32 / steps as f32;
        let (s, c) = (u + 0.19 * t).sin_cos();
        let (wave, lobe) = (3. * u).sin_cos();
        let m = 0.67 + 0.12 * lobe;
        let d = (0.29 + 0.07 * bass) * wave;
        for &(p, q) in &ring {
            let r = m + tube * q;
            let (y, z) = (r * s, d + tube * p);
            // Terminal cells are roughly twice as tall as they are wide.
            let x = (w as f32 * 0.5 + r * c * scale).floor() as usize;
            let row = (h as f32 * 0.5 + (y * a - z * b) * scale * 0.5).floor() as usize;
            if x >= w || row >= h {
                continue;
            }
            let cell = &mut depth[row * w + x];
            let z = y * b + z * a;
            if z <= cell.0 {
                continue;
            }
            let (ny, nz) = (s * q * a - p * b, s * q * b + p * a);
            let light = (-0.48 * c * q - 0.67 * ny + 0.53 * nz).max(0.);
            let shade = 0.19 + (0.75 + 0.22 * treble) * light + 0.12 * nz + 0.06 * energy;
            *cell = (z, (shade.clamp(0.18, 1.) * 10.).round() as u8);
        }
    }
    for (i, (_, shade)) in depth.into_iter().enumerate() {
        if shade == 0 {
            continue;
        }
        let color = match (theme.bg, theme.accent) {
            (Color::Rgb(r, g, b), Color::Rgb(x, y, z)) => {
                let mix =
                    |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * shade as f32 / 10.) as u8;
                Color::Rgb(mix(r, x), mix(g, y), mix(b, z))
            }
            _ if shade < 5 => theme.dim,
            _ => theme.accent,
        };
        put(
            buf,
            area.x + (i % w) as u16,
            area.y + (i / w) as u16,
            RAMP[shade as usize] as char,
            color,
        );
    }
}

/// One drawn bar: column offset, width, level, peak, frequency range.
struct Bar {
    x: usize,
    w: usize,
    v: f32,
    peak: f32,
    hz: Option<(f32, f32)>,
}

/// Resample `bands` into bars fitting `width` columns (max of each group keeps transients visible).
/// Peaks and edges come from `vis` and are valid for any band vector of `vis.bands.len()`.
fn layout_bars(vis: &VisualizerSnapshot, bands: &[f32], width: usize) -> Vec<Bar> {
    let len = bands.len();
    if len == 0 || width == 0 {
        return Vec::new();
    }
    let n = len.min((width / 2).max(1));
    let slot = (width / n).max(1);
    let bw = if slot >= 2 { slot - 1 } else { 1 };
    let pad = width.saturating_sub(n * slot) / 2;
    let edges_ok = vis.band_edges_hz.len() == len + 1;
    (0..n)
        .map(|i| {
            let (a, b) = (
                i * len / n,
                ((i + 1) * len / n).max(i * len / n + 1).min(len),
            );
            let max = |s: &[f32]| s.iter().copied().map(level).fold(0.0, f32::max);
            Bar {
                x: pad + i * slot,
                w: bw,
                v: max(&bands[a..b]),
                peak: vis.peaks.get(a..b).map(max).unwrap_or(0.0),
                hz: edges_ok.then(|| (vis.band_edges_hz[a], vis.band_edges_hz[b])),
            }
        })
        .collect()
}

/// Upward bars with eighth-block tops, gradient by height, and peak markers.
fn bars_up(buf: &mut Buffer, area: Rect, bars: &[Bar], theme: &Theme) {
    let h = area.height as usize;
    let bottom = area.bottom().saturating_sub(1);
    for bar in bars {
        let total = (bar.v * (h * 8) as f32).round() as usize;
        let peak_row = (bar.peak > 0.01).then(|| ((bar.peak * h as f32) as usize).min(h - 1));
        for dx in 0..bar.w {
            let x = area.x + (bar.x + dx) as u16;
            if x >= area.right() {
                break;
            }
            for r in 0..h {
                let y = bottom - r as u16;
                let fill = total.saturating_sub(r * 8).min(8);
                if fill > 0 {
                    put(buf, x, y, EIGHTHS[fill], theme.grad(r as f32 / h as f32));
                } else if r == 0 {
                    put(buf, x, y, '▁', theme.dim);
                } else if peak_row == Some(r) {
                    put(buf, x, y, '▔', theme.peak);
                }
            }
        }
    }
}

fn baseline(buf: &mut Buffer, area: Rect, y: u16, theme: &Theme) {
    for x in area.left()..area.right() {
        put(buf, x, y, '▁', theme.dim);
    }
}

pub fn spectrum(buf: &mut Buffer, area: Rect, vis: &VisualizerSnapshot, theme: &Theme, axis: bool) {
    let axis = axis && area.height >= 4;
    let bars_area = Rect {
        height: area.height - axis as u16,
        ..area
    };
    let bars = layout_bars(vis, &vis.bands, area.width as usize);
    if bars.is_empty() {
        baseline(buf, bars_area, bars_area.bottom().saturating_sub(1), theme);
    } else {
        bars_up(buf, bars_area, &bars, theme);
    }
    if axis {
        freq_axis(buf, area, &bars, theme);
    }
}

/// Column for frequency `f`: from band edges when known, else log scale 20 Hz..20 kHz.
fn x_for_freq(f: f32, bars: &[Bar], width: usize) -> Option<usize> {
    if let Some(Bar { hz: Some(_), .. }) = bars.first() {
        let last = bars.last()?.hz?.1;
        if f > last * 1.001 {
            return None;
        }
        return bars
            .iter()
            .find(|b| b.hz.is_some_and(|(lo, hi)| f >= lo && f < hi))
            .or(bars.last())
            .map(|b| b.x);
    }
    let t = (f / 20.0).ln() / 1000f32.ln();
    Some((t.clamp(0.0, 1.0) * width.saturating_sub(1) as f32) as usize)
}

fn freq_axis(buf: &mut Buffer, area: Rect, bars: &[Bar], theme: &Theme) {
    // Priority order: ends and 1 kHz first, then fill in.
    const LABELS: [(f32, &str); 9] = [
        (20.0, "20Hz"),
        (20000.0, "20kHz"),
        (1000.0, "1kHz"),
        (100.0, "100"),
        (10000.0, "10k"),
        (250.0, "250"),
        (5000.0, "5k"),
        (500.0, "500"),
        (2500.0, "2.5k"),
    ];
    let w = area.width as usize;
    let y = area.bottom().saturating_sub(1);
    let mut used = vec![false; w];
    for (f, label) in LABELS {
        let Some(x) = x_for_freq(f, bars, w) else {
            continue;
        };
        let len = label.len();
        if len > w {
            continue;
        }
        let x = x.min(w - len);
        let (lo, hi) = (x.saturating_sub(1), (x + len + 1).min(w));
        if used[lo..hi].iter().any(|u| *u) {
            continue;
        }
        used[lo..hi].iter_mut().for_each(|u| *u = true);
        buf.set_string(area.x + x as u16, y, label, Style::new().fg(theme.dim));
    }
}

/// Spectrum mirrored around the horizontal center line: left channel up, right channel down
/// (both fall back to the mono bands when per-channel bands are missing).
pub fn mirror<'a>(buf: &mut Buffer, area: Rect, vis: &'a VisualizerSnapshot, theme: &Theme) {
    let up_h = area.height.div_ceil(2);
    let up = Rect {
        height: up_h,
        ..area
    };
    let down = Rect {
        y: area.y + up_h,
        height: area.height - up_h,
        ..area
    };
    let chan = |c: &'a [f32]| {
        if c.len() == vis.bands.len() {
            c
        } else {
            &vis.bands[..]
        }
    };
    let (left, right) = (chan(&vis.bands_left), chan(&vis.bands_right));
    let bars = layout_bars(vis, left, area.width as usize);
    if bars.is_empty() {
        baseline(buf, up, up.bottom().saturating_sub(1), theme);
        return;
    }
    bars_up(buf, up, &bars, theme);
    let h = down.height as usize;
    for bar in &layout_bars(vis, right, area.width as usize) {
        let halves = (bar.v * (h * 2) as f32).round() as usize;
        for dx in 0..bar.w {
            let x = area.x + (bar.x + dx) as u16;
            if x >= area.right() {
                break;
            }
            for r in 0..h {
                let ch = match halves.saturating_sub(r * 2) {
                    0 => continue,
                    1 => '▀',
                    _ => '▇',
                };
                put(
                    buf,
                    x,
                    down.y + r as u16,
                    ch,
                    theme.grad(r as f32 / h.max(1) as f32),
                );
            }
        }
    }
}

/// Braille dot canvas: 2x4 dots per cell.
struct Braille {
    w: usize,
    h: usize,
    cells: Vec<u8>,
}

impl Braille {
    fn new(area: Rect) -> Self {
        let (w, h) = (area.width as usize, area.height as usize);
        Self {
            w: w * 2,
            h: h * 4,
            cells: vec![0; w * h],
        }
    }
    fn set(&mut self, x: i64, y: i64) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h {
            return;
        }
        let (x, y) = (x as usize, y as usize);
        const BITS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];
        self.cells[(y / 4) * (self.w / 2) + x / 2] |= BITS[x % 2][y % 4];
    }
    fn line(&mut self, (x0, y0): (f32, f32), (x1, y1): (f32, f32)) {
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).ceil().max(1.0) as usize;
        for i in 0..=steps.min(4096) {
            let t = i as f32 / steps as f32;
            self.set(
                (x0 + (x1 - x0) * t).round() as i64,
                (y0 + (y1 - y0) * t).round() as i64,
            );
        }
    }
    fn draw(&self, buf: &mut Buffer, area: Rect, color: impl Fn(usize) -> Color) {
        let cw = self.w / 2;
        for (i, bits) in self.cells.iter().enumerate() {
            if *bits != 0 {
                let ch = char::from_u32(0x2800 + *bits as u32).unwrap_or('⣿');
                put(
                    buf,
                    area.x + (i % cw) as u16,
                    area.y + (i / cw) as u16,
                    ch,
                    color(i / cw),
                );
            }
        }
    }
}

/// Trace `samples` across the canvas, centered vertically in dot rows [top, top+height).
fn trace(c: &mut Braille, samples: &[f32], top: f32, height: f32) {
    let mid = top + height / 2.0;
    let amp = (height / 2.0 - 0.5).max(0.0);
    let y = |s: f32| {
        mid - (if s.is_finite() {
            s.clamp(-1.0, 1.0)
        } else {
            0.0
        }) * amp
    };
    if samples.is_empty() {
        c.line((0.0, mid), (c.w as f32 - 1.0, mid));
        return;
    }
    let mut prev = None;
    for x in 0..c.w {
        let p = (x as f32, y(samples[x * samples.len() / c.w]));
        c.line(prev.unwrap_or(p), p);
        prev = Some(p);
    }
}

/// Stereo waveform: left channel on top, right on the bottom.
pub fn waveform(buf: &mut Buffer, area: Rect, vis: &VisualizerSnapshot, theme: &Theme) {
    let mut c = Braille::new(area);
    let half = (c.h / 2) as f32;
    trace(&mut c, &vis.wave_left, 0.0, half);
    let rest = c.h as f32 - half;
    trace(&mut c, &vis.wave_right, half, rest);
    let split = area.height as usize / 2;
    c.draw(buf, area, |row| {
        if row < split {
            theme.accent
        } else {
            theme.accent2
        }
    });
}

/// Mono (L+R)/2 time-trace oscilloscope over the full area.
///
/// Triggered like a hardware scope: the window (half the buffer) starts at the first rising
/// zero crossing in the first half, so periodic signals stand still between frames. Without a
/// crossing (silence, DC) the window starts at the oldest sample.
pub fn oscilloscope(buf: &mut Buffer, area: Rect, vis: &VisualizerSnapshot, theme: &Theme) {
    let mono: Vec<f32> = match (vis.wave_left.is_empty(), vis.wave_right.is_empty()) {
        (false, false) => vis
            .wave_left
            .iter()
            .zip(&vis.wave_right)
            .map(|(l, r)| (l + r) * 0.5)
            .collect(),
        (false, true) => vis.wave_left.clone(),
        _ => vis.wave_right.clone(),
    };
    let win = triggered(&mono);
    let mut c = Braille::new(area);
    let h = c.h as f32;
    trace(&mut c, win, 0.0, h);
    let rows = area.height as usize;
    c.draw(buf, area, |row| {
        let d = (row as f32 + 0.5) / rows as f32 - 0.5;
        theme.grad(d.abs() * 2.0)
    });
}

/// Half-length window starting at the first rising zero crossing in the first half.
fn triggered(s: &[f32]) -> &[f32] {
    let win = s.len() / 2;
    if win < 2 {
        return s;
    }
    let start = (1..=s.len() - win)
        .find(|&i| s[i - 1] <= 0.0 && s[i] > 0.0)
        .unwrap_or(0);
    &s[start..start + win]
}

/// Radial bars around a base circle; Braille dots are ~square so the circle keeps its aspect.
pub fn circular(buf: &mut Buffer, area: Rect, vis: &VisualizerSnapshot, theme: &Theme) {
    let mut c = Braille::new(area);
    let (cx, cy) = (c.w as f32 / 2.0, c.h as f32 / 2.0);
    let rmax = (cx.min(cy) - 1.0).max(1.0);
    let r0 = rmax * 0.35;
    // One dot per unit of circumference keeps the ring closed at any size.
    let n_ring = ((std::f32::consts::TAU * r0).ceil() as usize).clamp(16, 4096);
    for i in 0..n_ring {
        let a = std::f32::consts::TAU * i as f32 / n_ring as f32;
        c.set(
            (cx + r0 * a.cos()).round() as i64,
            (cy + r0 * a.sin()).round() as i64,
        );
    }
    let n = vis.bands.len();
    for (i, v) in vis.bands.iter().enumerate() {
        let a = std::f32::consts::TAU * i as f32 / n as f32 - std::f32::consts::FRAC_PI_2;
        let r = r0 + (rmax - r0) * level(*v);
        c.line(
            (cx + r0 * a.cos(), cy + r0 * a.sin()),
            (cx + r * a.cos(), cy + r * a.sin()),
        );
    }
    let rows = area.height as usize;
    c.draw(buf, area, |row| {
        let d = ((row as f32 + 0.5) / rows as f32 - 0.5).abs() * 2.0;
        theme.grad(d)
    });
}

/// Spectrogram: newest row on top, shade + gradient by level.
pub fn waterfall(buf: &mut Buffer, area: Rect, vis: &VisualizerSnapshot, theme: &Theme) {
    const SHADES: [char; 5] = [' ', '░', '▒', '▓', '█'];
    if vis.waterfall.is_empty() {
        baseline(buf, area, area.y, theme);
        return;
    }
    let w = area.width as usize;
    for (r, row) in vis.waterfall.iter().take(area.height as usize).enumerate() {
        if row.is_empty() {
            continue;
        }
        for x in 0..w {
            let (a, b) = (
                x * row.len() / w,
                ((x + 1) * row.len() / w).max(x * row.len() / w + 1),
            );
            let v = row[a..b.min(row.len())]
                .iter()
                .copied()
                .map(level)
                .fold(0.0, f32::max);
            let s = ((v * 4.0).round() as usize).min(4);
            if s > 0 {
                put(
                    buf,
                    area.x + x as u16,
                    area.y + r as u16,
                    SHADES[s],
                    theme.grad(v),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(n: usize) -> VisualizerSnapshot {
        let bands: Vec<f32> = (0..n).map(|i| i as f32 / n as f32).collect();
        VisualizerSnapshot {
            peaks: bands.iter().map(|v| (v + 0.1).min(1.0)).collect(),
            band_edges_hz: (0..=n)
                .map(|i| 20.0 * 1000f32.powf(i as f32 / n as f32))
                .collect(),
            wave_left: (0..256).map(|i| (i as f32 / 10.0).sin()).collect(),
            wave_right: (0..256).map(|i| (i as f32 / 7.0).cos()).collect(),
            waterfall: vec![bands.clone(); 8],
            bands,
            ..Default::default()
        }
    }

    fn text(buf: &Buffer) -> String {
        buf.content().iter().map(|c| c.symbol()).collect()
    }

    #[test]
    fn orbit_tracks_pcm_energy_frequency_and_motion() {
        use crate::dsp::{Analyzer, DspConfig, analyzer::tests::stereo_sine};
        let draw = |snap: &VisualizerSnapshot| {
            let area = Rect::new(0, 0, 56, 26);
            let mut buf = Buffer::empty(area);
            render(
                &mut buf,
                area,
                snap,
                VisMode::Orbit,
                &Theme::by_name("aura"),
                true,
            );
            text(&buf)
        };
        let mut dsp = Analyzer::new(&DspConfig::default(), 48_000);
        dsp.push(&[0.; 8192]);
        let still = draw(dsp.analyze(true));
        assert!(still.contains('@') && still.contains('~'));
        assert_eq!(draw(dsp.analyze(true)), still);
        dsp.push(&stereo_sine(48_000, 4096, 90., 90., 0));
        let bass = draw(dsp.analyze(true));
        assert_ne!(bass, still);
        dsp.reset();
        dsp.push(&stereo_sine(48_000, 4096, 6000., 6000., 0));
        let bright = draw(dsp.analyze(true));
        assert_ne!(bass, bright);
        for _ in 0..30 {
            dsp.push(&stereo_sine(48_000, 1600, 6000., 6000., 0));
            dsp.analyze(true);
        }
        let moving = draw(dsp.snapshot());
        for _ in 0..30 {
            dsp.push(&stereo_sine(48_000, 1600, 6000., 6000., 0));
            dsp.analyze(true);
        }
        assert_ne!(moving, draw(dsp.snapshot()));
        dsp.push(&[0.; 8192]);
        let quiet = draw(dsp.analyze(true));
        assert_eq!(quiet, draw(dsp.analyze(true)));
    }

    #[test]
    fn all_modes_any_size() {
        for (w, h) in [(0, 0), (1, 1), (2, 1), (3, 5), (40, 10), (250, 60)] {
            for n in [0, 1, 7, 64, 300] {
                for m in VisMode::ALL {
                    let area = Rect::new(0, 0, w, h);
                    let mut buf = Buffer::empty(area);
                    render(&mut buf, area, &snap(n), m, &Theme::by_name("nord"), true);
                }
            }
        }
    }

    #[test]
    fn oscilloscope_trigger_and_circle_aspect() {
        let s: Vec<f32> = (0..200).map(|i| ((i as f32 + 7.0) / 10.0).sin()).collect();
        let w = triggered(&s);
        assert_eq!(w.len(), 100);
        assert!(
            w[0] > 0.0 && w[0] < 0.2,
            "starts just after rising zero crossing"
        );
        assert_eq!(triggered(&[0.5; 10]).len(), 5);
        assert!(triggered(&[]).is_empty() && triggered(&[1.0]).len() == 1);

        // Ring only (no bands): bounding box is twice as wide as tall in cells = round on screen.
        let area = Rect::new(0, 0, 60, 30);
        let mut buf = Buffer::empty(area);
        circular(
            &mut buf,
            area,
            &VisualizerSnapshot::default(),
            &Theme::by_name("nord"),
        );
        let lit: Vec<(u16, u16)> = (0..30)
            .flat_map(|y| (0..60).map(move |x| (x, y)))
            .filter(|&(x, y)| buf[(x, y)].symbol() != " ")
            .collect();
        let span = |f: fn(&(u16, u16)) -> u16| {
            lit.iter().map(f).max().unwrap() - lit.iter().map(f).min().unwrap() + 1
        };
        let (bw, bh) = (span(|p| p.0), span(|p| p.1));
        assert!((bw as i32 - 2 * bh as i32).abs() <= 2, "{bw}x{bh}");
    }

    #[test]
    fn mirror_left_up_right_down() {
        let mut v = snap(32);
        v.bands_left = vec![1.0; 32];
        v.bands_right = vec![0.0; 32];
        let area = Rect::new(0, 0, 40, 10);
        let mut buf = Buffer::empty(area);
        mirror(&mut buf, area, &v, &Theme::by_name("nord"));
        let row = |y: u16| (0..40).map(|x| buf[(x, y)].symbol()).collect::<String>();
        assert!(row(0).contains('▇'));
        assert!(row(9).trim().is_empty(), "{}", row(9));
    }

    #[test]
    fn spectrum_bars_and_axis() {
        let area = Rect::new(0, 0, 80, 10);
        let mut buf = Buffer::empty(area);
        let th = Theme::by_name("cyberpunk");
        spectrum(&mut buf, area, &snap(64), &th, true);
        let t = text(&buf);
        assert!(
            t.contains('▇') && !t.contains('█') && t.contains("20Hz") && t.contains("1kHz"),
            "{t}"
        );
        // Peak caps use the `peak` role.
        let cap = buf.content().iter().find(|c| c.symbol() == "▔");
        assert!(cap.is_none_or(|c| c.fg == th.peak));
        // No axis when the caller turns it off (compact).
        let mut buf = Buffer::empty(area);
        spectrum(&mut buf, area, &snap(64), &th, false);
        assert!(!text(&buf).contains("20Hz"));
        // Silence: flat baseline, no bars.
        let mut buf = Buffer::empty(area);
        spectrum(&mut buf, area, &VisualizerSnapshot::default(), &th, true);
        let t = text(&buf);
        assert!(t.contains('▁') && !t.contains('▇'));
    }
}
