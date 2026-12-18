//! Play queue semantics. Pure data; the app drives the engine from it.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::types::{RepeatMode, TrackInfo};

#[derive(Debug, Default, Clone)]
pub struct Queue {
    pub items: Vec<TrackInfo>,
    /// Index into `items` of the current track.
    pub current: Option<usize>,
    pub repeat: RepeatMode,
    pub shuffle: bool,
    /// Play order (indices into `items`). Identity unless shuffling; current track first
    /// when a shuffle is generated.
    order: Vec<usize>,
}

/// Fisher-Yates with a tiny xorshift64 seeded from the clock (no `rand` dependency).
fn shuffled(n: usize) -> Vec<usize> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let mut s = nanos ^ 0x9E37_79B9_7F4A_7C15 ^ (n as u64).rotate_left(32);
    let mut v: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        v.swap(i, (s % (i as u64 + 1)) as usize);
    }
    v
}

impl Queue {
    pub fn add(&mut self, tracks: Vec<TrackInfo>) {
        self.items.extend(tracks);
        self.order.clear();
        if self.shuffle && self.current.is_some() {
            self.sync_order();
        }
    }
    pub fn replace(&mut self, tracks: Vec<TrackInfo>) {
        self.items = tracks;
        self.current = None;
        self.order.clear();
    }
    pub fn current_track(&self) -> Option<&TrackInfo> {
        self.current.and_then(|i| self.items.get(i))
    }
    /// Remove item; keeps `current` pointing at the same track (None if it was removed).
    pub fn remove(&mut self, index: usize) {
        if index >= self.items.len() {
            return;
        }
        self.items.remove(index);
        self.current = match self.current {
            Some(c) if c == index => None,
            Some(c) if c > index => Some(c - 1),
            c => c,
        };
        self.order.retain(|&i| i != index);
        for i in &mut self.order {
            if *i > index {
                *i -= 1;
            }
        }
    }
    pub fn clear(&mut self) {
        self.items.clear();
        self.current = None;
        self.order.clear();
    }
    /// Make `index` current and return it if valid.
    pub fn jump(&mut self, index: usize) -> Option<usize> {
        (index < self.items.len()).then(|| {
            self.current = Some(index);
            if self.shuffle {
                self.sync_order();
            }
            index
        })
    }

    /// Preview the tracks `next` (manual skip) would reach, without advancing playback or
    /// predicting a future reshuffle. Repeat-one is ignored: listing the current track as
    /// "up next" is noise.
    pub fn upcoming(&self, from: usize) -> impl Iterator<Item = &TrackInfo> {
        let start = if self.shuffle {
            self.order.iter().position(|&i| i == from)
        } else {
            Some(from)
        };
        (1..=2).map_while(move |offset| {
            let pos = start?.checked_add(offset)?;
            let index = match self.repeat {
                _ if self.shuffle => *self.order.get(pos)?,
                RepeatMode::All => pos.checked_rem(self.items.len())?,
                _ => pos,
            };
            (index != from).then_some(())?;
            self.items.get(index)
        })
    }
    /// Advance. `auto` = track finished naturally (RepeatMode::One replays). Manual next ignores One.
    /// Returns new current index, or None at end of queue (RepeatMode::Off).
    pub fn next(&mut self, auto: bool) -> Option<usize> {
        if self.items.is_empty() {
            return None;
        }
        if auto && self.repeat == RepeatMode::One && self.current.is_some() {
            return self.current;
        }
        self.sync_order();
        let next = match self.position() {
            None => Some(self.order[0]),
            Some(p) if p + 1 < self.order.len() => Some(self.order[p + 1]),
            Some(_) if self.repeat == RepeatMode::All => {
                if self.shuffle {
                    // New cycle: fresh order, avoid replaying the track that just ended.
                    self.order = shuffled(self.items.len());
                    if self.order.len() > 1 && Some(self.order[0]) == self.current {
                        self.order.swap(0, 1);
                    }
                }
                Some(self.order[0])
            }
            Some(_) => None,
        };
        if next.is_some() {
            self.current = next;
        }
        next
    }
    pub fn prev(&mut self) -> Option<usize> {
        self.sync_order();
        let p = self.position()?;
        let prev = if p > 0 {
            self.order[p - 1]
        } else if self.repeat == RepeatMode::All {
            *self.order.last()?
        } else {
            self.order[0]
        };
        self.current = Some(prev);
        self.current
    }
    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        self.order.clear();
        self.sync_order();
    }
    pub fn cycle_repeat(&mut self) {
        self.repeat = self.repeat.next();
    }
    pub fn move_item(&mut self, from: usize, to: usize) {
        let n = self.items.len();
        if from >= n || to >= n || from == to {
            return;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        let map = |i: usize| {
            if i == from {
                to
            } else if from < to && (from + 1..=to).contains(&i) {
                i - 1
            } else if to < from && (to..from).contains(&i) {
                i + 1
            } else {
                i
            }
        };
        self.current = self.current.map(map);
        if self.shuffle {
            for i in &mut self.order {
                *i = map(*i);
            }
        } else {
            self.order.clear();
        }
    }

    /// Rebuild the play order if it is stale (items changed, shuffle flag flipped directly).
    fn sync_order(&mut self) {
        let n = self.items.len();
        let identity = !self.shuffle;
        let stale = self.order.len() != n
            || (identity && self.order.iter().enumerate().any(|(k, &i)| k != i));
        if !stale {
            return;
        }
        if identity {
            self.order = (0..n).collect();
        } else {
            self.order = shuffled(n);
            if let Some(p) = self
                .current
                .and_then(|c| self.order.iter().position(|&i| i == c))
            {
                self.order.swap(0, p);
            }
        }
    }

    fn position(&self) -> Option<usize> {
        let c = self.current?;
        self.order.iter().position(|&i| i == c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upcoming_ignores_repeat_one_and_never_lists_current() {
        let mut q = q(4);
        q.jump(1);
        let titles = |q: &Queue| q.upcoming(1).map(|t| t.title.clone()).collect::<Vec<_>>();
        q.repeat = RepeatMode::One;
        assert_eq!(titles(&q), ["2", "3"]);
        q.repeat = RepeatMode::All;
        q.jump(3);
        assert_eq!(
            q.upcoming(3).map(|t| t.title.clone()).collect::<Vec<_>>(),
            ["0", "1"]
        );
        let mut solo = super::tests::q(1);
        solo.jump(0);
        assert_eq!(solo.upcoming(0).count(), 0);
        q.repeat = RepeatMode::One;
        q.toggle_shuffle();
        let cur = q.current.unwrap();
        let next: Vec<_> = q.upcoming(cur).collect();
        assert_eq!(next.len(), 2);
        assert!(next.iter().all(|t| t.title != cur.to_string()));
    }

    fn q(n: usize) -> Queue {
        let mut q = Queue::default();
        q.add(
            (0..n)
                .map(|i| TrackInfo {
                    title: i.to_string(),
                    ..Default::default()
                })
                .collect(),
        );
        q
    }

    fn title(q: &Queue) -> &str {
        &q.current_track().unwrap().title
    }

    #[test]
    fn add_does_not_set_current_and_jump_validates() {
        let mut q = q(3);
        assert_eq!(q.current, None);
        assert_eq!(q.jump(5), None);
        assert_eq!(q.jump(2), Some(2));
    }

    #[test]
    fn repeat_off_stops_at_end() {
        let mut q = q(3);
        assert_eq!(q.next(false), Some(0));
        assert_eq!(q.next(true), Some(1));
        assert_eq!(q.next(true), Some(2));
        assert_eq!(q.next(true), None);
        assert_eq!(q.current, Some(2));
        assert_eq!(q.prev(), Some(1));
        assert_eq!(q.prev(), Some(0));
        assert_eq!(q.prev(), Some(0)); // stays at start
    }

    #[test]
    fn repeat_one_replays_only_on_auto() {
        let mut q = q(3);
        q.repeat = RepeatMode::One;
        q.jump(1);
        assert_eq!(q.next(true), Some(1));
        assert_eq!(q.next(false), Some(2));
    }

    #[test]
    fn repeat_all_wraps_both_ways() {
        let mut q = q(3);
        q.repeat = RepeatMode::All;
        q.jump(2);
        assert_eq!(q.next(true), Some(0));
        assert_eq!(q.prev(), Some(2));
    }

    #[test]
    fn shuffle_visits_each_once_per_cycle() {
        let mut q = q(20);
        q.repeat = RepeatMode::All;
        q.jump(7);
        q.toggle_shuffle();
        for _cycle in 0..3 {
            let mut seen = vec![*q.current.as_ref().unwrap()];
            for _ in 0..19 {
                seen.push(q.next(true).unwrap());
            }
            seen.sort();
            assert_eq!(seen, (0..20).collect::<Vec<_>>());
            q.next(true); // start of next cycle
        }
        q.repeat = RepeatMode::Off;
        q.toggle_shuffle();
        assert!(!q.shuffle);
    }

    #[test]
    fn shuffle_off_end_returns_none() {
        let mut q = q(5);
        q.jump(3);
        q.toggle_shuffle();
        let mut seen = vec![3];
        while let Some(i) = q.next(true) {
            seen.push(i);
        }
        seen.sort();
        assert_eq!(seen, vec![0, 1, 2, 3, 4]);
    }

    #[test]
    fn remove_fixes_current() {
        let mut q = q(4);
        q.jump(2);
        q.remove(0);
        assert_eq!((q.current, title(&q)), (Some(1), "2"));
        q.remove(3); // out of range: no-op
        q.remove(2);
        assert_eq!(title(&q), "2");
        q.remove(1);
        assert_eq!(q.current, None);
        assert_eq!(q.items.len(), 1);
    }

    #[test]
    fn remove_under_shuffle_keeps_order_valid() {
        let mut q = q(6);
        q.jump(0);
        q.toggle_shuffle();
        q.remove(3);
        let mut seen = vec![0];
        while let Some(i) = q.next(true) {
            seen.push(i);
        }
        seen.sort();
        assert_eq!(seen, (0..5).collect::<Vec<_>>());
    }

    #[test]
    fn move_keeps_current_track() {
        let mut q = q(5);
        q.jump(1);
        q.move_item(0, 4);
        assert_eq!((q.current, title(&q)), (Some(0), "1"));
        q.move_item(0, 3);
        assert_eq!((q.current, title(&q)), (Some(3), "1"));
        q.move_item(4, 0);
        assert_eq!((q.current, title(&q)), (Some(4), "1"));
        let titles: Vec<_> = q.items.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["0", "2", "3", "4", "1"]);
        assert_eq!(q.next(false), None);
    }
}
