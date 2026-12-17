//! Key handling. `Action` is the app-wide action set; `keybindings` maps keys to it.

pub mod keybindings;

/// Global (main view) actions. The file browser and search box consume their own keys
/// so typing never triggers playback shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Quit,
    TogglePlay,
    Stop,
    Next,
    Prev,
    /// Seconds, negative = back.
    SeekBy(i32),
    /// Percent points, negative = down.
    VolumeBy(i8),
    ToggleMute,
    CycleVisualizer,
    ToggleFullscreen,
    CycleTheme,
    ToggleShuffle,
    CycleRepeat,
    OpenBrowser,
    /// Play the queue item under the cursor.
    Confirm,
    Back,
    Up,
    Down,
    PageUp,
    PageDown,
    Top,
    Bottom,
    RemoveFromQueue,
    /// Move queue item under cursor up/down.
    MoveUp,
    MoveDown,
    ToggleFavorite,
    Search,
    FocusNext,
    FocusPrev,
    ToggleHelp,
    /// Cycle cover art style (half-block, ASCII, Braille, blocks, mono, off).
    CycleArtwork,
}
