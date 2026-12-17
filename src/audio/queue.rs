//! Play queue semantics (audio-owned). Pure data; the app drives the engine from it.

use crate::types::{RepeatMode, TrackInfo};

#[derive(Debug, Default, Clone)]
pub struct Queue {
    pub items: Vec<TrackInfo>,
    /// Index into `items` of the current track.
    pub current: Option<usize>,
    pub repeat: RepeatMode,
    pub shuffle: bool,
}

impl Queue {
    pub fn add(&mut self, tracks: Vec<TrackInfo>) {
        self.items.extend(tracks);
    }
    pub fn replace(&mut self, tracks: Vec<TrackInfo>) {
        self.items = tracks;
        self.current = None;
    }
    pub fn current_track(&self) -> Option<&TrackInfo> {
        self.current.and_then(|i| self.items.get(i))
    }
    /// Remove item; keeps `current` pointing at the same track (None if it was removed).
    pub fn remove(&mut self, index: usize) {
        let _ = index;
        todo!()
    }
    pub fn clear(&mut self) {
        self.items.clear();
        self.current = None;
    }
    /// Make `index` current and return it if valid.
    pub fn jump(&mut self, index: usize) -> Option<usize> {
        let _ = index;
        todo!()
    }
    /// Advance. `auto` = track finished naturally (RepeatMode::One replays). Manual next ignores One.
    /// Returns new current index, or None at end of queue (RepeatMode::Off).
    pub fn next(&mut self, auto: bool) -> Option<usize> {
        let _ = auto;
        todo!()
    }
    pub fn prev(&mut self) -> Option<usize> {
        todo!()
    }
    pub fn toggle_shuffle(&mut self) {
        todo!()
    }
    pub fn cycle_repeat(&mut self) {
        self.repeat = self.repeat.next();
    }
    pub fn move_item(&mut self, from: usize, to: usize) {
        let _ = (from, to);
        todo!()
    }
}
