//! Color themes and terminal color-capability fallback (tui-owned).

use std::sync::OnceLock;

use ratatui::style::{Color, Modifier, Style};

/// Number of gradient stops (low → high) used by visualizers.
pub const GRADIENT: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    pub bg: Color,
    pub fg: Color,
    pub dim: Color,
    pub accent: Color,
    pub accent2: Color,
    pub border: Color,
    pub highlight_bg: Color,
    pub highlight_fg: Color,
    pub gradient: [Color; GRADIENT],
    pub warning: Color,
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

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb(r, g, b)
}

impl Theme {
    /// Theme for a name in `crate::config::THEMES`; unknown names give cyberpunk.
    pub fn by_name(name: &str) -> Theme {
        match name.to_ascii_lowercase().as_str() {
            "matrix" => Theme {
                name: "matrix",
                bg: rgb(0, 10, 2),
                fg: rgb(180, 255, 180),
                dim: rgb(0, 120, 40),
                accent: rgb(0, 255, 70),
                accent2: rgb(150, 255, 150),
                border: rgb(0, 140, 50),
                highlight_bg: rgb(0, 255, 70),
                highlight_fg: rgb(0, 10, 2),
                gradient: [
                    rgb(0, 70, 20),
                    rgb(0, 120, 35),
                    rgb(0, 170, 50),
                    rgb(0, 215, 65),
                    rgb(0, 255, 80),
                    rgb(190, 255, 190),
                ],
                warning: rgb(255, 220, 0),
                depth: ColorDepth::TrueColor,
            },
            "dracula" => Theme {
                name: "dracula",
                bg: rgb(40, 42, 54),
                fg: rgb(248, 248, 242),
                dim: rgb(98, 114, 164),
                accent: rgb(255, 121, 198),
                accent2: rgb(139, 233, 253),
                border: rgb(189, 147, 249),
                highlight_bg: rgb(68, 71, 90),
                highlight_fg: rgb(248, 248, 242),
                gradient: [
                    rgb(80, 250, 123),
                    rgb(139, 233, 253),
                    rgb(189, 147, 249),
                    rgb(255, 121, 198),
                    rgb(255, 184, 108),
                    rgb(255, 85, 85),
                ],
                warning: rgb(241, 250, 140),
                depth: ColorDepth::TrueColor,
            },
            "sunset" => Theme {
                name: "sunset",
                bg: rgb(25, 12, 30),
                fg: rgb(255, 230, 210),
                dim: rgb(140, 90, 110),
                accent: rgb(255, 120, 60),
                accent2: rgb(255, 200, 90),
                border: rgb(180, 70, 100),
                highlight_bg: rgb(255, 120, 60),
                highlight_fg: rgb(25, 12, 30),
                gradient: [
                    rgb(80, 40, 140),
                    rgb(160, 40, 140),
                    rgb(230, 60, 110),
                    rgb(255, 110, 70),
                    rgb(255, 170, 60),
                    rgb(255, 230, 120),
                ],
                warning: rgb(255, 230, 120),
                depth: ColorDepth::TrueColor,
            },
            "monochrome" => Theme {
                name: "monochrome",
                bg: Color::Black,
                fg: Color::White,
                dim: Color::DarkGray,
                accent: Color::White,
                accent2: Color::Gray,
                border: Color::Gray,
                highlight_bg: Color::White,
                highlight_fg: Color::Black,
                gradient: [
                    Color::DarkGray,
                    Color::DarkGray,
                    Color::Gray,
                    Color::Gray,
                    Color::White,
                    Color::White,
                ],
                warning: Color::White,
                depth: ColorDepth::TrueColor,
            },
            "nord" => Theme {
                name: "nord",
                bg: rgb(46, 52, 64),
                fg: rgb(216, 222, 233),
                dim: rgb(97, 110, 136),
                accent: rgb(136, 192, 208),
                accent2: rgb(129, 161, 193),
                border: rgb(94, 129, 172),
                highlight_bg: rgb(136, 192, 208),
                highlight_fg: rgb(46, 52, 64),
                gradient: [
                    rgb(94, 129, 172),
                    rgb(129, 161, 193),
                    rgb(136, 192, 208),
                    rgb(143, 188, 187),
                    rgb(163, 190, 140),
                    rgb(235, 203, 139),
                ],
                warning: rgb(235, 203, 139),
                depth: ColorDepth::TrueColor,
            },
            "gruvbox" => Theme {
                name: "gruvbox",
                bg: rgb(40, 40, 40),
                fg: rgb(235, 219, 178),
                dim: rgb(146, 131, 116),
                accent: rgb(254, 128, 25),
                accent2: rgb(184, 187, 38),
                border: rgb(124, 111, 100),
                highlight_bg: rgb(254, 128, 25),
                highlight_fg: rgb(40, 40, 40),
                gradient: [
                    rgb(69, 133, 136),
                    rgb(104, 157, 106),
                    rgb(184, 187, 38),
                    rgb(250, 189, 47),
                    rgb(254, 128, 25),
                    rgb(251, 73, 52),
                ],
                warning: rgb(250, 189, 47),
                depth: ColorDepth::TrueColor,
            },
            "catppuccin" => Theme {
                name: "catppuccin",
                bg: rgb(30, 30, 46),
                fg: rgb(205, 214, 244),
                dim: rgb(108, 112, 134),
                accent: rgb(203, 166, 247),
                accent2: rgb(137, 180, 250),
                border: rgb(88, 91, 112),
                highlight_bg: rgb(203, 166, 247),
                highlight_fg: rgb(30, 30, 46),
                gradient: [
                    rgb(137, 180, 250),
                    rgb(116, 199, 236),
                    rgb(148, 226, 213),
                    rgb(166, 227, 161),
                    rgb(249, 226, 175),
                    rgb(243, 139, 168),
                ],
                warning: rgb(249, 226, 175),
                depth: ColorDepth::TrueColor,
            },
            _ => Theme {
                name: "cyberpunk",
                bg: rgb(10, 8, 20),
                fg: rgb(230, 230, 255),
                dim: rgb(110, 100, 150),
                accent: rgb(255, 0, 200),
                accent2: rgb(0, 240, 255),
                border: rgb(90, 60, 160),
                highlight_bg: rgb(255, 0, 200),
                highlight_fg: rgb(10, 8, 20),
                gradient: [
                    rgb(0, 240, 255),
                    rgb(0, 160, 255),
                    rgb(120, 80, 255),
                    rgb(200, 40, 255),
                    rgb(255, 0, 200),
                    rgb(255, 220, 0),
                ],
                warning: rgb(255, 200, 0),
                depth: ColorDepth::TrueColor,
            },
        }
    }

    /// Downgrade every color to what `depth` can show.
    pub fn adapt(mut self, depth: ColorDepth) -> Theme {
        let d = |c| downgrade(c, depth);
        for c in [
            &mut self.bg,
            &mut self.fg,
            &mut self.dim,
            &mut self.accent,
            &mut self.accent2,
            &mut self.border,
            &mut self.highlight_bg,
            &mut self.highlight_fg,
            &mut self.warning,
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

    pub fn fg(&self, c: Color) -> Style {
        Style::new().fg(c)
    }

    /// Cursor/selection style; uses reverse video when colors are unavailable.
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
    fn every_theme_resolves() {
        for name in crate::config::THEMES {
            assert_eq!(Theme::by_name(name).name, *name);
        }
        assert_eq!(Theme::by_name("nope").name, "cyberpunk");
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
            downgrade(rgb(255, 0, 0), ColorDepth::Ansi256),
            Color::Indexed(196)
        );
        assert_eq!(
            downgrade(rgb(128, 128, 128), ColorDepth::Ansi256),
            Color::Indexed(244)
        );
        assert_eq!(
            downgrade(rgb(250, 10, 10), ColorDepth::Ansi16),
            Color::LightRed
        );
        assert_eq!(
            downgrade(Color::Indexed(196), ColorDepth::Ansi16),
            Color::LightRed
        );
        assert_eq!(downgrade(rgb(1, 2, 3), ColorDepth::Mono), Color::Reset);
        for name in crate::config::THEMES {
            let t = Theme::by_name(name).adapt(ColorDepth::Ansi16);
            assert!(
                t.gradient
                    .iter()
                    .all(|c| !matches!(c, Color::Rgb(..) | Color::Indexed(_)))
            );
            let t = Theme::by_name(name).adapt(ColorDepth::Ansi256);
            assert!(t.gradient.iter().all(|c| !matches!(c, Color::Rgb(..))));
            let t = Theme::by_name(name).adapt(ColorDepth::Mono);
            assert!(t.highlight().add_modifier.contains(Modifier::REVERSED));
        }
    }
}
