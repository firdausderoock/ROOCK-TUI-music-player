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
    /// Queue panel: mark / unmark the item under the cursor.
    ToggleMark,
    /// Queue panel: put back the last removal or clear.
    UndoRemove,
    /// Queue panel: ask, then remove everything but the playing track.
    ClearQueue,
    /// Move queue item under cursor up/down.
    MoveUp,
    MoveDown,
    ToggleFavorite,
    Search,
    FocusNext,
    FocusPrev,
    ToggleHelp,
}
