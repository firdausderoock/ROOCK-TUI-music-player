//! Small text helpers shared by the renderers (unicode-width aware, never panic).

use std::time::Duration;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Display width of `s` in terminal cells.
pub fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// Truncate `s` to at most `max` cells, ending with `…` when cut.
pub fn fit(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut w = 0;
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if w + cw > max - 1 {
            break;
        }
        w += cw;
        out.push(c);
    }
    out.push('…');
    out
}

/// Truncate from the left (keeps the end, e.g. of a path), starting with `…` when cut.
pub fn fit_left(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut rev = Vec::new();
    let mut w = 0;
    for c in s.chars().rev() {
        let cw = c.width().unwrap_or(0);
        if w + cw > max - 1 {
            break;
        }
        w += cw;
        rev.push(c);
    }
    std::iter::once('…').chain(rev.into_iter().rev()).collect()
}

/// `mm:ss`, or `h:mm:ss` from one hour.
pub fn fmt_dur(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

pub fn human_size(b: u64) -> String {
    const U: [&str; 5] = ["B", "K", "M", "G", "T"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

/// Rect of at most `w`x`h` centered in `area` (clipped to it).
pub fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect {
        x: area.x.saturating_add((area.width - w) / 2),
        y: area.y.saturating_add((area.height - h) / 2),
        width: w,
        height: h,
    }
}

/// Overlay chrome (§4.9): `pop` filled with `surface`, rounded `accent` border, `title` spans
/// in the top border. Returns the inner rect. Never `Clear`: that leaves `Color::Reset` bg.
pub fn overlay(
    buf: &mut Buffer,
    pop: Rect,
    title: &[(&str, Style)],
    theme: &super::theme::Theme,
) -> Rect {
    let pop = pop.intersection(*buf.area());
    if pop.width < 4 || pop.height < 3 {
        return Rect::default();
    }
    let surface = Style::new().bg(theme.surface);
    for y in pop.top()..pop.bottom() {
        hline(
            buf,
            pop.x,
            y,
            pop.width,
            " ",
            theme.fg(theme.fg).bg(theme.surface),
        );
    }
    let b = theme.fg(theme.accent).bg(theme.surface);
    let (r, bot) = (pop.right() - 1, pop.bottom() - 1);
    hline(buf, pop.x + 1, pop.y, pop.width - 2, "─", b);
    hline(buf, pop.x + 1, bot, pop.width - 2, "─", b);
    for y in pop.y + 1..bot {
        put(buf, pop.x, y, "│", 1, b);
        put(buf, r, y, "│", 1, b);
    }
    put(buf, pop.x, pop.y, "╭", 1, b);
    put(buf, r, pop.y, "╮", 1, b);
    put(buf, pop.x, bot, "╰", 1, b);
    put(buf, r, bot, "╯", 1, b);
    let mut x = pop.x + 2;
    for (s, st) in title {
        let room = r.saturating_sub(x) as usize;
        x += put(buf, x, pop.y, s, room, st.patch(surface));
    }
    Rect::new(pop.x + 1, pop.y + 1, pop.width - 2, pop.height - 2)
}

/// Clamp a possibly NaN/out-of-range level to 0..=1.
pub fn level(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Write `s` at (x, y), clipped to the buffer and to `max` cells; returns the cells used.
/// Out-of-buffer positions are a no-op (ratatui's `set_stringn` panics on them).
pub fn put(buf: &mut Buffer, x: u16, y: u16, s: &str, max: usize, style: Style) -> u16 {
    let a = *buf.area();
    if y < a.y || y >= a.bottom() || x < a.x || x >= a.right() {
        return 0;
    }
    let max = max.min((a.right() - x) as usize);
    buf.set_stringn(x, y, s, max, style).0 - x
}

/// `s` repeated to fill `w` cells from (x, y) (rules, frame edges).
pub fn hline(buf: &mut Buffer, x: u16, y: u16, w: u16, s: &str, style: Style) {
    for i in 0..w {
        put(buf, x.saturating_add(i), y, s, 1, style);
    }
}

/// Split `s` at the last `sep` whose head fits `w`; the tail is cut to `w`.
/// No usable separator: `s` cut to `w` and an empty tail.
pub fn split_at_sep(s: &str, sep: &str, w: usize) -> (String, String) {
    if width(s) <= w {
        return (s.to_string(), String::new());
    }
    match s
        .match_indices(sep)
        .map(|(i, _)| i)
        .filter(|&i| width(&s[..i]) <= w)
        .last()
    {
        Some(i) => (s[..i].to_string(), fit(&s[i + sep.len()..], w)),
        None => (fit(s, w), String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation() {
        assert_eq!(fit("hello", 10), "hello");
        assert_eq!(fit("hello world", 6), "hello…");
        assert_eq!(fit("日本語の曲", 5), "日本…");
        assert_eq!(fit("abc", 0), "");
        assert_eq!(fit_left("/a/b/c/long", 6), "…/long");
        assert!(width(&fit("ü wide 曲曲曲曲", 7)) <= 7);
        assert_eq!(fmt_dur(Duration::from_secs(243)), "04:03");
        assert_eq!(fmt_dur(Duration::from_secs(3723)), "1:02:03");
        assert_eq!(human_size(1536), "1.5 K");
        assert_eq!(level(f32::NAN), 0.0);
        let r = centered(Rect::new(0, 0, 10, 4), 20, 2);
        assert_eq!(r, Rect::new(0, 1, 10, 2));
        let tech = "FLAC · 44.1 kHz · 16-bit · stereo · 1411 kbps";
        assert_eq!(
            split_at_sep(tech, " · ", 42),
            (
                "FLAC · 44.1 kHz · 16-bit · stereo".into(),
                "1411 kbps".into()
            )
        );
        assert_eq!(split_at_sep(tech, " · ", 99), (tech.into(), String::new()));
        assert_eq!(
            split_at_sep("abcdef", " · ", 3),
            ("ab…".into(), String::new())
        );
        let mut b = Buffer::empty(Rect::new(0, 0, 4, 1));
        assert_eq!(put(&mut b, 2, 0, "hello", 9, Style::new()), 2);
        assert_eq!(put(&mut b, 9, 9, "x", 9, Style::new()), 0);
    }
}
