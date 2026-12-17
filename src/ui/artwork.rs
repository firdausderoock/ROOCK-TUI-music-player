//! Cover art: decode once, render as colored ASCII / half-blocks / Braille (tui-owned).
//! Public API is the lead contract.
//!
//! Rendering samples the ≤160 px buffer directly every frame (area-averaged grid, at most a
//! few tens of thousands of pixel reads). That is cheap enough at 60 FPS and avoids a cache
//! that would need interior mutability behind `&App`.
//! ponytail: no per-(area, mode) cache; add one in `App` if profiling ever shows art cost.

use std::io::Cursor;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use crate::types::ArtMode;
use crate::ui::theme::{ColorDepth, Theme};

/// Decoded cover, downscaled so its longest side is at most `MAX_SIDE` px.
#[derive(Clone, Debug, PartialEq)]
pub struct Artwork {
    pub width: u32,
    pub height: u32,
    /// Row-major RGB8.
    pub rgb: Vec<u8>,
}

/// Reject covers with a side larger than this (decompression-bomb guard).
const MAX_INPUT_SIDE: u32 = 8192;
const RAMP: &[u8] = b" .:-=+*#%@";

impl Artwork {
    pub const MAX_SIDE: u32 = 160;

    /// Decode JPEG/PNG bytes. None on any failure (never panics).
    pub fn from_bytes(bytes: &[u8]) -> Option<Artwork> {
        std::panic::catch_unwind(|| Self::decode(bytes))
            .ok()
            .flatten()
    }

    fn decode(bytes: &[u8]) -> Option<Artwork> {
        let mut reader = image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_INPUT_SIDE);
        limits.max_image_height = Some(MAX_INPUT_SIDE);
        limits.max_alloc = Some(256 * 1024 * 1024);
        reader.limits(limits);
        let img = reader.decode().ok()?.into_rgb8();
        let (w, h) = img.dimensions();
        if w == 0 || h == 0 {
            return None;
        }
        let img = if w.max(h) > Self::MAX_SIDE {
            let s = Self::MAX_SIDE as f64 / w.max(h) as f64;
            let nw = ((w as f64 * s).round() as u32).clamp(1, Self::MAX_SIDE);
            let nh = ((h as f64 * s).round() as u32).clamp(1, Self::MAX_SIDE);
            image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle)
        } else {
            img
        };
        Some(Artwork {
            width: img.width(),
            height: img.height(),
            rgb: img.into_raw(),
        })
    }

    fn valid(&self) -> bool {
        self.width > 0
            && self.height > 0
            && self.rgb.len() >= self.width as usize * self.height as usize * 3
    }

    /// Average color of each cell of a `gw`x`gh` grid laid over the whole image.
    fn grid(&self, gw: usize, gh: usize) -> Vec<[u8; 3]> {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut out = Vec::with_capacity(gw * gh);
        for gy in 0..gh {
            let (y0, y1) = span(gy, gh, h);
            for gx in 0..gw {
                let (x0, x1) = span(gx, gw, w);
                let mut sum = [0u32; 3];
                for y in y0..y1 {
                    let row = &self.rgb[(y * w + x0) * 3..(y * w + x1) * 3];
                    for p in row.as_chunks::<3>().0 {
                        sum[0] += p[0] as u32;
                        sum[1] += p[1] as u32;
                        sum[2] += p[2] as u32;
                    }
                }
                let n = ((x1 - x0) * (y1 - y0)).max(1) as u32;
                out.push(sum.map(|s| (s / n) as u8));
            }
        }
        out
    }
}

/// Source pixel range [a, b) for grid index `i` of `n` over `len` pixels; never empty.
fn span(i: usize, n: usize, len: usize) -> (usize, usize) {
    let a = (i * len / n).min(len - 1);
    let b = ((i + 1) * len / n).clamp(a + 1, len);
    (a, b)
}

fn lum(p: [u8; 3]) -> f32 {
    (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0
}

fn ramp(p: [u8; 3]) -> char {
    RAMP[((lum(p) * RAMP.len() as f32) as usize).min(RAMP.len() - 1)] as char
}

/// Largest `cols`x`rows` box fitting `area` with the image's aspect ratio, given cells are
/// twice as tall as wide (one cell = 1x2 square units).
pub fn fit(area: Rect, w: u32, h: u32) -> (u16, u16) {
    if area.is_empty() || w == 0 || h == 0 {
        return (0, 0);
    }
    let s = (area.width as f64 / w as f64).min(2.0 * area.height as f64 / h as f64);
    let cols = ((w as f64 * s).round() as u16).clamp(1, area.width);
    let rows = ((h as f64 * s / 2.0).round() as u16).clamp(1, area.height);
    (cols, rows)
}

/// Render `art` into `area` preserving aspect ratio (terminal cells ~2:1 tall), centered.
pub fn render(frame: &mut Frame, area: Rect, art: &Artwork, mode: ArtMode, theme: &Theme) {
    render_buf(frame.buffer_mut(), area, art, mode, theme);
}

/// Buffer-level renderer behind `render` (usable without a `Frame`).
pub fn render_buf(buf: &mut Buffer, area: Rect, art: &Artwork, mode: ArtMode, theme: &Theme) {
    let area = area.intersection(*buf.area());
    if mode == ArtMode::Off || area.is_empty() || !art.valid() {
        return;
    }
    let (cols, rows) = fit(area, art.width, art.height);
    let r = super::widgets::centered(area, cols, rows);
    let (cw, ch) = (r.width as usize, r.height as usize);
    let mono = theme.depth == ColorDepth::Mono;
    // Monochrome terminals cannot show fg/bg pixel pairs or colored blocks: use the ramp.
    let mode = match mode {
        ArtMode::HalfBlock | ArtMode::Blocks | ArtMode::Ascii if mono => ArtMode::Mono,
        m => m,
    };
    let rgb = |p: [u8; 3]| theme.color(Color::Rgb(p[0], p[1], p[2]));
    let mut put = |i: usize, sym: char, fg: Color, bg: Option<Color>| {
        let (x, y) = (r.x + (i % cw) as u16, r.y + (i / cw) as u16);
        if let Some(c) = buf.cell_mut((x, y)) {
            c.set_char(sym).set_fg(fg);
            if let Some(bg) = bg {
                c.set_bg(bg);
            }
        }
    };
    match mode {
        ArtMode::HalfBlock => {
            let g = art.grid(cw, ch * 2);
            for i in 0..cw * ch {
                let (x, y) = (i % cw, i / cw);
                let (top, bot) = (g[2 * y * cw + x], g[(2 * y + 1) * cw + x]);
                put(i, '▀', rgb(top), Some(rgb(bot)));
            }
        }
        ArtMode::Blocks => {
            for (i, p) in art.grid(cw, ch).into_iter().enumerate() {
                put(i, '█', rgb(p), None);
            }
        }
        ArtMode::Ascii => {
            for (i, p) in art.grid(cw, ch).into_iter().enumerate() {
                put(i, ramp(p), rgb(p), None);
            }
        }
        ArtMode::Mono => {
            for (i, p) in art.grid(cw, ch).into_iter().enumerate() {
                put(i, ramp(p), theme.fg, None);
            }
        }
        ArtMode::Braille => {
            // Dots on where brighter than the image's mean luminance; cell colored by its average.
            let dots = art.grid(cw * 2, ch * 4);
            let mean = dots.iter().map(|p| lum(*p)).sum::<f32>() / dots.len().max(1) as f32;
            const BITS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];
            for (i, p) in art.grid(cw, ch).into_iter().enumerate() {
                let (x, y) = (i % cw, i / cw);
                let mut bits = 0u8;
                for (dx, col) in BITS.iter().enumerate() {
                    for (dy, bit) in col.iter().enumerate() {
                        if lum(dots[(y * 4 + dy) * cw * 2 + x * 2 + dx]) > mean {
                            bits |= bit;
                        }
                    }
                }
                let sym = char::from_u32(0x2800 + bits as u32).unwrap_or(' ');
                put(i, sym, if mono { theme.fg } else { rgb(p) }, None);
            }
        }
        ArtMode::Off => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_keeps_aspect() {
        // Square image: twice as many columns as rows.
        assert_eq!(fit(Rect::new(0, 0, 40, 20), 64, 64), (40, 20));
        assert_eq!(fit(Rect::new(0, 0, 100, 10), 64, 64), (20, 10));
        // 2:1 wide image.
        assert_eq!(fit(Rect::new(0, 0, 40, 40), 160, 80), (40, 10));
        assert_eq!(fit(Rect::new(0, 0, 0, 5), 1, 1), (0, 0));
        assert_eq!(span(0, 10, 1), (0, 1));
        assert_eq!(span(9, 3, 3), (2, 3));
    }
}
