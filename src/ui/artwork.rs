//! Cover art: decode once, render as colored ASCII / half-blocks / Braille (tui-owned).
//! Public API is the lead contract.

use ratatui::Frame;
use ratatui::layout::Rect;

use crate::types::ArtMode;
use crate::ui::theme::Theme;

/// Decoded cover, downscaled so its longest side is at most `MAX_SIDE` px.
#[derive(Clone, Debug, PartialEq)]
pub struct Artwork {
    pub width: u32,
    pub height: u32,
    /// Row-major RGB8.
    pub rgb: Vec<u8>,
}

impl Artwork {
    pub const MAX_SIDE: u32 = 160;

    /// Decode JPEG/PNG bytes. None on any failure (never panics).
    pub fn from_bytes(bytes: &[u8]) -> Option<Artwork> {
        let _ = bytes;
        None
    }
}

/// Render `art` into `area` preserving aspect ratio (terminal cells ~2:1 tall), centered.
pub fn render(frame: &mut Frame, area: Rect, art: &Artwork, mode: ArtMode, theme: &Theme) {
    let _ = (frame, area, art, mode, theme);
}
