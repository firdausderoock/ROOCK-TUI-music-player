//! Color themes and terminal color-capability fallback.

use std::sync::OnceLock;

use ratatui::style::{Color, Modifier, Style};

/// Number of gradient stops (low → high) used by visualizers.
pub const GRADIENT: usize = 6;

/// Roles per UI_SPEC §3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    pub bg: Color,
    pub fg: Color,
    pub dim: Color,
    pub accent: Color,
    pub accent2: Color,
    /// Hairlines, outer frame, progress track.
    pub rule: Color,
    /// Cover tile and overlays: a darker well.
    pub surface: Color,
    /// Spectrum peak caps.
    pub peak: Color,
    pub warning: Color,
    pub highlight_bg: Color,
    pub highlight_fg: Color,
    pub gradient: [Color; GRADIENT],
    /// Depth the colors were adapted to (`by_name` gives TrueColor; `adapt` lowers it).
    /// Renderers that compute colors at draw time (artwork) downgrade through this.
    pub depth: ColorDepth,
}

/// What the terminal can display.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ColorDepth {
    /// NO_COLOR / dumb terminal: no colors, modifiers only.
    Mono,
    Ansi16,
    Ansi256,
    TrueColor,
}

const fn h(x: u32) -> Color {
    Color::Rgb((x >> 16) as u8, (x >> 8) as u8, x as u8)
}

/// `r` = bg fg dim accent accent2 rule surface peak warning highlight_bg highlight_fg.
const fn t(name: &'static str, r: [u32; 11], g: [u32; GRADIENT]) -> Theme {
    Theme {
        name,
        bg: h(r[0]),
        fg: h(r[1]),
        dim: h(r[2]),
        accent: h(r[3]),
        accent2: h(r[4]),
        rule: h(r[5]),
        surface: h(r[6]),
        peak: h(r[7]),
        warning: h(r[8]),
        highlight_bg: h(r[9]),
        highlight_fg: h(r[10]),
        gradient: [h(g[0]), h(g[1]), h(g[2]), h(g[3]), h(g[4]), h(g[5])],
        depth: ColorDepth::TrueColor,
    }
}

#[rustfmt::skip]
const PALETTE: [Theme; 13] = [
    t("aura", [0x0b0e12, 0xe6e8eb, 0x7d848c, 0x6ee0b8, 0xa6e8c4, 0x2c333b, 0x151d24, 0xdcc48e, 0xf0a35e, 0x6ee0b8, 0x0b0e12],
        [0x2f6e80, 0x3b8a8e, 0x4aab9c, 0x5ccfa8, 0x84dcb7, 0xa6e8c4]),
    t("cyberpunk", [0x0a0814, 0xe6e6ff, 0x7a6ea6, 0xff00c8, 0x00f0ff, 0x2b2150, 0x17122e, 0x00f0ff, 0xffc800, 0xff00c8, 0x0a0814],
        [0x00f0ff, 0x00a0ff, 0x7850ff, 0xc828ff, 0xff00c8, 0xffdc00]),
    t("matrix", [0x000a02, 0xb4ffb4, 0x007828, 0x00ff46, 0x96ff96, 0x0a2e14, 0x04180a, 0x96ff96, 0xffdc00, 0x00ff46, 0x000a02],
        [0x004614, 0x007823, 0x00aa32, 0x00d741, 0x00ff50, 0xbeffbe]),
    t("dracula", [0x282a36, 0xf8f8f2, 0x7b88b8, 0xff79c6, 0x8be9fd, 0x44475a, 0x21222c, 0x8be9fd, 0xf1fa8c, 0x44475a, 0xf8f8f2],
        [0x50fa7b, 0x8be9fd, 0xbd93f9, 0xff79c6, 0xffb86c, 0xff5555]),
    t("sunset", [0x190c1e, 0xffe6d2, 0xa0687e, 0xff783c, 0xffc85a, 0x3d2140, 0x2a1530, 0xffc85a, 0xffe678, 0xff783c, 0x190c1e],
        [0x50288c, 0xa0288c, 0xe63c6e, 0xff6e46, 0xffaa3c, 0xffe678]),
    Theme {
        name: "monochrome",
        bg: Color::Black, fg: Color::White, dim: Color::DarkGray, accent: Color::White,
        accent2: Color::Gray, rule: Color::DarkGray, surface: Color::Black, peak: Color::Gray,
        warning: Color::White, highlight_bg: Color::White, highlight_fg: Color::Black,
        gradient: [Color::DarkGray, Color::DarkGray, Color::Gray, Color::Gray, Color::White, Color::White],
        depth: ColorDepth::TrueColor,
    },
    t("nord", [0x2e3440, 0xd8dee9, 0x8691a8, 0x88c0d0, 0x81a1c1, 0x434c5e, 0x272c36, 0x81a1c1, 0xebcb8b, 0x88c0d0, 0x2e3440],
        [0x5e81ac, 0x81a1c1, 0x88c0d0, 0x8fbcbb, 0xa3be8c, 0xebcb8b]),
    t("gruvbox", [0x282828, 0xebdbb2, 0x928374, 0xfe8019, 0xb8bb26, 0x504945, 0x1d2021, 0xb8bb26, 0xfabd2f, 0xfe8019, 0x282828],
        [0x458588, 0x689d6a, 0xb8bb26, 0xfabd2f, 0xfe8019, 0xfb4934]),
    t("gruvbox-light", [0xfbf1c7, 0x3c3836, 0x7c6f64, 0xaf3a03, 0x076678, 0xd5c4a1, 0xf2e5bc, 0x076678, 0x9d0006, 0xaf3a03, 0xfbf1c7],
        [0x076678, 0x427b58, 0x79740e, 0xb57614, 0xaf3a03, 0x9d0006]),
    t("catppuccin-mocha", [0x1e1e2e, 0xcdd6f4, 0x7f849c, 0xcba6f7, 0x89b4fa, 0x45475a, 0x181825, 0xfab387, 0xf38ba8, 0xcba6f7, 0x1e1e2e],
        [0x89b4fa, 0x74c7ec, 0x89dceb, 0x94e2d5, 0xa6e3a1, 0xf9e2af]),
    t("catppuccin-macchiato", [0x24273a, 0xcad3f5, 0x8087a2, 0xc6a0f6, 0x8aadf4, 0x494d64, 0x1e2030, 0xf5a97f, 0xed8796, 0xc6a0f6, 0x24273a],
        [0x8aadf4, 0x7dc4e4, 0x91d7e3, 0x8bd5ca, 0xa6da95, 0xeed49f]),
    t("catppuccin-frappe", [0x303446, 0xc6d0f5, 0x949cbb, 0xca9ee6, 0x8caaee, 0x51576d, 0x292c3c, 0xef9f76, 0xe78284, 0xca9ee6, 0x303446],
        [0x8caaee, 0x85c1dc, 0x99d1db, 0x81c8be, 0xa6d189, 0xe5c890]),
    t("catppuccin-latte", [0xeff1f5, 0x4c4f69, 0x6c6f85, 0x8839ef, 0x1e66f5, 0xbcc0cc, 0xe6e9ef, 0xe64553, 0xd20f39, 0xccd0da, 0x4c4f69],
        [0x1e66f5, 0x209fb5, 0x04a5e5, 0x179299, 0x40a02b, 0xdf8e1d]),
];

/// Hue roles at 16 colours: accent, accent2, peak, warning, highlight_bg, highlight_fg, gradient.
type Hues16 = (Color, Color, Color, Color, Color, Color, [Color; GRADIENT]);

#[rustfmt::skip]
fn hues16(name: &str) -> Hues16 {
    use Color::*;
    match name {
        "aura" => (Cyan, LightCyan, Yellow, LightRed, Cyan, Black,
            [Blue, Cyan, Cyan, Green, LightGreen, LightCyan]),
        "matrix" => (LightGreen, Green, White, LightYellow, LightGreen, Black,
            [DarkGray, Green, Green, Green, LightGreen, White]),
        "dracula" => (LightMagenta, LightCyan, LightCyan, LightYellow, LightMagenta, Black,
            [LightGreen, LightCyan, LightBlue, LightMagenta, Yellow, LightRed]),
        "sunset" => (LightRed, Yellow, Yellow, LightYellow, LightRed, Black,
            [Magenta, Magenta, LightRed, LightRed, Yellow, LightYellow]),
        "monochrome" => (White, Gray, Gray, White, White, Black,
            [DarkGray, DarkGray, Gray, Gray, White, White]),
        "nord" => (Cyan, LightBlue, LightBlue, Yellow, Cyan, Black,
            [Blue, LightBlue, Cyan, Cyan, Green, Yellow]),
        "gruvbox" => (Yellow, Green, Green, LightRed, Yellow, Black,
            [Blue, Cyan, Green, Yellow, LightRed, Red]),
        "gruvbox-light" => (Red, Blue, Blue, Magenta, Red, White,
            [Blue, Cyan, Green, Yellow, Red, Magenta]),
        "catppuccin-mocha" | "catppuccin-macchiato" | "catppuccin-frappe" => (
            LightMagenta, LightBlue, LightRed, LightRed, LightMagenta, Black,
            [LightBlue, LightBlue, LightCyan, Cyan, LightGreen, LightYellow]),
        "catppuccin-latte" => (Magenta, Blue, Red, Red, Gray, Black,
            [Blue, Cyan, Cyan, Cyan, Green, Yellow]),
        _ => (LightMagenta, LightCyan, LightCyan, Yellow, LightMagenta, Black,
            [LightCyan, Cyan, LightBlue, Magenta, LightMagenta, LightYellow]),
    }
}

impl Theme {
    /// Theme for a name in `crate::config::THEMES` or an alias; unknown names give aura.
    pub fn by_name(name: &str) -> Theme {
        let n = crate::config::resolve_theme(name).unwrap_or("aura");
        PALETTE
            .into_iter()
            .find(|t| t.name == n)
            .unwrap_or(PALETTE[0])
    }

    pub fn is_light(&self) -> bool {
        matches!(self.name, "gruvbox-light" | "catppuccin-latte")
    }

    /// Downgrade every color to what `depth` can show (UI_SPEC §7.2).
    pub fn adapt(mut self, depth: ColorDepth) -> Theme {
        if depth == ColorDepth::Ansi16 && self.depth > depth {
            use Color::*;
            (self.bg, self.surface, self.fg, self.dim, self.rule) = if self.is_light() {
                (White, White, Black, DarkGray, Gray)
            } else {
                (Black, Black, White, DarkGray, DarkGray)
            };
            let g;
            (
                self.accent,
                self.accent2,
                self.peak,
                self.warning,
                self.highlight_bg,
                self.highlight_fg,
                g,
            ) = hues16(self.name);
            self.gradient = g;
        }
        let d = |c| downgrade(c, depth);
        for c in [
            &mut self.bg,
            &mut self.fg,
            &mut self.dim,
            &mut self.accent,
            &mut self.accent2,
            &mut self.rule,
            &mut self.surface,
            &mut self.peak,
            &mut self.warning,
            &mut self.highlight_bg,
            &mut self.highlight_fg,
        ] {
            *c = d(*c);
        }
        for c in &mut self.gradient {
            *c = d(*c);
        }
        self.depth = self.depth.min(depth);
        self
    }

    pub fn base(&self) -> Style {
        Style::new().fg(self.fg).bg(self.bg)
    }

    /// Foreground only: the cell keeps the bg painted under it (`base()` or `surface`), so
    /// text on overlays and the cover tile stays on `surface`.
    pub fn fg(&self, c: Color) -> Style {
        Style::new().fg(c)
    }

    /// `c` in bold: accent/warning labels, keys, badges.
    pub fn bold(&self, c: Color) -> Style {
        self.fg(c).add_modifier(Modifier::BOLD)
    }

    /// Secondary text in `dim`; the DIM modifier carries it when colours are off.
    pub fn muted(&self) -> Style {
        if self.depth == ColorDepth::Mono {
            Style::new().add_modifier(Modifier::DIM)
        } else {
            self.fg(self.dim)
        }
    }

    /// Cursor row and focus chip; reverse video when colors are unavailable.
    pub fn highlight(&self) -> Style {
        if self.highlight_bg == Color::Reset {
            Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD)
        } else {
            Style::new()
                .fg(self.highlight_fg)
                .bg(self.highlight_bg)
                .add_modifier(Modifier::BOLD)
        }
    }

    /// Downgrade a runtime color (e.g. cover pixels) to this theme's depth.
    pub fn color(&self, c: Color) -> Color {
        downgrade(c, self.depth)
    }

    /// Gradient stop for a 0..=1 position.
    pub fn grad(&self, t: f32) -> Color {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.gradient[((t * GRADIENT as f32) as usize).min(GRADIENT - 1)]
    }
}

/// Pure detection from environment lookups (`get("NO_COLOR")` etc.), testable without touching env.
pub fn detect_color_depth(get: impl Fn(&str) -> Option<String>) -> ColorDepth {
    if get("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        return ColorDepth::Mono;
    }
    let term = get("TERM").unwrap_or_default().to_ascii_lowercase();
    if term == "dumb" {
        return ColorDepth::Mono;
    }
    let ct = get("COLORTERM").unwrap_or_default().to_ascii_lowercase();
    // Windows Terminal sets WT_SESSION and supports 24-bit color but no COLORTERM.
    if ct == "truecolor" || ct == "24bit" || get("WT_SESSION").is_some() {
        return ColorDepth::TrueColor;
    }
    if term.contains("256color") {
        return ColorDepth::Ansi256;
    }
    ColorDepth::Ansi16
}

/// Process-wide depth, detected once from the real environment.
pub fn detected_depth() -> ColorDepth {
    static D: OnceLock<ColorDepth> = OnceLock::new();
    *D.get_or_init(|| detect_color_depth(|k| std::env::var(k).ok()))
}

const NAMED: [(Color, (u8, u8, u8)); 16] = [
    (Color::Black, (0, 0, 0)),
    (Color::Red, (205, 0, 0)),
    (Color::Green, (0, 205, 0)),
    (Color::Yellow, (205, 205, 0)),
    (Color::Blue, (0, 0, 238)),
    (Color::Magenta, (205, 0, 205)),
    (Color::Cyan, (0, 205, 205)),
    (Color::Gray, (229, 229, 229)),
    (Color::DarkGray, (127, 127, 127)),
    (Color::LightRed, (255, 0, 0)),
    (Color::LightGreen, (0, 255, 0)),
    (Color::LightYellow, (255, 255, 0)),
    (Color::LightBlue, (92, 92, 255)),
    (Color::LightMagenta, (255, 0, 255)),
    (Color::LightCyan, (0, 255, 255)),
    (Color::White, (255, 255, 255)),
];

const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];

fn dist(a: (u8, u8, u8), b: (u8, u8, u8)) -> u32 {
    let d = |x: u8, y: u8| (x as i32 - y as i32).pow(2) as u32;
    d(a.0, b.0) + d(a.1, b.1) + d(a.2, b.2)
}

fn indexed_rgb(i: u8) -> (u8, u8, u8) {
    match i {
        0..=15 => NAMED[i as usize].1,
        16..=231 => {
            let i = i - 16;
            (
                CUBE[(i / 36) as usize],
                CUBE[((i / 6) % 6) as usize],
                CUBE[(i % 6) as usize],
            )
        }
        _ => {
            let v = 8 + 10 * (i - 232);
            (v, v, v)
        }
    }
}

fn to_256(c: (u8, u8, u8)) -> u8 {
    let q = |v: u8| {
        (0..6)
            .min_by_key(|&i| (CUBE[i] as i32 - v as i32).abs())
            .unwrap_or(0) as u8
    };
    let (r, g, b) = (q(c.0), q(c.1), q(c.2));
    let cube = 16 + 36 * r + 6 * g + b;
    let avg = ((c.0 as u32 + c.1 as u32 + c.2 as u32) / 3) as u8;
    let grey = 232 + (avg.saturating_sub(3) / 10).min(23);
    if dist(indexed_rgb(grey), c) < dist(indexed_rgb(cube), c) {
        grey
    } else {
        cube
    }
}

fn to_16(c: (u8, u8, u8)) -> Color {
    NAMED
        .iter()
        .min_by_key(|(_, v)| dist(*v, c))
        .map(|(n, _)| *n)
        .unwrap_or(Color::White)
}

/// Downgrade one color to the given depth.
pub fn downgrade(c: Color, depth: ColorDepth) -> Color {
    match (depth, c) {
        (ColorDepth::Mono, _) => Color::Reset,
        (ColorDepth::TrueColor, c) => c,
        (ColorDepth::Ansi256, Color::Rgb(r, g, b)) => Color::Indexed(to_256((r, g, b))),
        (ColorDepth::Ansi16, Color::Rgb(r, g, b)) => to_16((r, g, b)),
        (ColorDepth::Ansi16, Color::Indexed(i)) => to_16(indexed_rgb(i)),
        (_, c) => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> ColorDepth {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        detect_color_depth(|k| m.get(k).cloned())
    }

    #[test]
    fn every_theme_resolves_distinct() {
        let mut seen = Vec::new();
        for name in crate::config::THEMES {
            let t = Theme::by_name(name);
            assert_eq!(t.name, *name);
            assert!(!seen.contains(&t), "{name} duplicates another theme");
            seen.push(t);
        }
        assert_eq!(seen.len(), PALETTE.len());
        assert_eq!(Theme::by_name("nope").name, "aura");
        assert_eq!(
            Theme::by_name("Catppuccin"),
            Theme::by_name("catppuccin-mocha")
        );
    }

    #[test]
    fn depth_detection() {
        assert_eq!(
            env(&[("NO_COLOR", "1"), ("COLORTERM", "truecolor")]),
            ColorDepth::Mono
        );
        assert_eq!(
            env(&[("NO_COLOR", ""), ("COLORTERM", "truecolor")]),
            ColorDepth::TrueColor
        );
        assert_eq!(env(&[("COLORTERM", "24bit")]), ColorDepth::TrueColor);
        assert_eq!(env(&[("TERM", "xterm-256color")]), ColorDepth::Ansi256);
        assert_eq!(env(&[("TERM", "xterm")]), ColorDepth::Ansi16);
        assert_eq!(env(&[("TERM", "dumb")]), ColorDepth::Mono);
        assert_eq!(env(&[("WT_SESSION", "x")]), ColorDepth::TrueColor);
        assert_eq!(env(&[]), ColorDepth::Ansi16);
    }

    #[test]
    fn downgrades() {
        assert_eq!(
            downgrade(h(0xff0000), ColorDepth::Ansi256),
            Color::Indexed(196)
        );
        assert_eq!(
            downgrade(h(0x808080), ColorDepth::Ansi256),
            Color::Indexed(244)
        );
        assert_eq!(downgrade(h(0xfa0a0a), ColorDepth::Ansi16), Color::LightRed);
        assert_eq!(
            downgrade(Color::Indexed(196), ColorDepth::Ansi16),
            Color::LightRed
        );
        assert_eq!(downgrade(h(0x010203), ColorDepth::Mono), Color::Reset);
        let named = |c: &Color| !matches!(c, Color::Rgb(..) | Color::Indexed(_));
        for name in crate::config::THEMES {
            let t = Theme::by_name(name).adapt(ColorDepth::Ansi16);
            assert!(t.gradient.iter().all(named));
            assert!([t.bg, t.fg, t.rule, t.surface, t.peak].iter().all(named));
            let t = Theme::by_name(name).adapt(ColorDepth::Ansi256);
            assert!(t.gradient.iter().all(|c| !matches!(c, Color::Rgb(..))));
            assert!(!matches!(t.surface, Color::Rgb(..)) && !matches!(t.peak, Color::Rgb(..)));
            let t = Theme::by_name(name).adapt(ColorDepth::Mono);
            assert!(t.highlight().add_modifier.contains(Modifier::REVERSED));
            assert_eq!(
                (t.rule, t.surface, t.peak),
                (Color::Reset, Color::Reset, Color::Reset)
            );
        }
        // §7.8 explicit table, not nearest-match.
        let a = Theme::by_name("aura").adapt(ColorDepth::Ansi16);
        assert_eq!(
            (a.accent, a.peak, a.bg),
            (Color::Cyan, Color::Yellow, Color::Black)
        );
        let l = Theme::by_name("catppuccin-latte").adapt(ColorDepth::Ansi16);
        assert_eq!(
            (l.bg, l.fg, l.highlight_bg),
            (Color::White, Color::Black, Color::Gray)
        );
    }

    /// Port of palette.py `ratio()`; WCAG 2.x contrast ratio.
    fn ratio(a: Color, b: Color) -> f64 {
        let rgb = |c: Color| match c {
            Color::Rgb(r, g, b) => (r, g, b),
            Color::Indexed(i) => indexed_rgb(i),
            c => NAMED.iter().find(|(n, _)| *n == c).map(|x| x.1).unwrap(),
        };
        let lum = |c: Color| {
            let (r, g, b) = rgb(c);
            let ch = |v: u8| {
                let v = v as f64 / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn contrast_every_theme_and_depth() {
        assert!((ratio(Color::Black, Color::White) - 21.0).abs() < 1e-9);
        for name in crate::config::THEMES {
            for depth in [
                ColorDepth::TrueColor,
                ColorDepth::Ansi256,
                ColorDepth::Ansi16,
            ] {
                let t = Theme::by_name(name).adapt(depth);
                for (a, b, min, what) in [
                    (t.fg, t.bg, 4.5, "fg/bg"),
                    (t.dim, t.bg, 3.0, "dim/bg"),
                    (t.fg, t.surface, 4.5, "fg/surface"),
                    (t.dim, t.surface, 3.0, "dim/surface"),
                    (t.highlight_fg, t.highlight_bg, 4.5, "hl"),
                    (t.accent, t.bg, 3.0, "accent/bg"),
                    (t.peak, t.bg, 3.0, "peak/bg"),
                ] {
                    let r = ratio(a, b);
                    assert!(r >= min, "{name} {depth:?} {what} {r:.2} < {min}");
                }
            }
        }
    }

    #[test]
    fn light_flag_matches_luminance() {
        for t in PALETTE {
            assert_eq!(t.is_light(), ratio(t.bg, Color::Black) > 9.0, "{}", t.name);
        }
    }
}
