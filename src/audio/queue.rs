//! Play queue semantics. Pure data; the app drives the engine from it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::types::{RepeatMode, TrackInfo};

/// Result of `enqueue` / `play_next`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AddReport {
    pub added: usize,
    /// Same file already queued (or twice in one batch): not added again.
    pub already: usize,
    /// Play next only: queued tracks moved up next instead of duplicated.
    pub moved: usize,
}

impl AddReport {
    pub fn merge(&mut self, o: AddReport) {
        self.added += o.added;
        self.already += o.already;
        self.moved += o.moved;
    }
}

/// The last removal, kept for one level of undo.
#[derive(Clone, Debug)]
pub struct Removal {
    /// (original index, track), ascending.
    items: Vec<(usize, TrackInfo)>,
    /// Original index of the current track when it was among the removed.
    current: Option<usize>,
    order: Vec<usize>,
    len: usize,
    cursor: usize,
    /// Made by "clear queue".
    pub cleared: bool,
}

impl Removal {
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn first_title(&self) -> &str {
        self.items.first().map_or("", |(_, t)| t.title.as_str())
    }
}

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
    /// Last removal for `undo_remove`; dropped by `replace`.
    pub undo: Option<Removal>,
    /// Stored path -> same-file key.
    /// ponytail: canonicalize runs on the UI thread, once per distinct path (cached, never
    /// evicted). Move it to the import worker if adding huge libraries ever stalls a frame.
    canon: HashMap<PathBuf, PathBuf>,
}

/// Same-file key: the canonical path, else the stored path (missing file, odd mount).
fn canon(cache: &mut HashMap<PathBuf, PathBuf>, p: &Path) -> PathBuf {
    if let Some(k) = cache.get(p) {
        return k.clone();
    }
    let k = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    cache.insert(p.to_path_buf(), k.clone());
    k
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
        let old = self.items.len();
        self.items.extend(tracks);
        if self.shuffle && self.current.is_some() && self.order.len() == old {
            // New tracks go after everything already lined up, so play-next picks stay next.
            // ponytail: appended tracks shuffle among themselves only; mixing them into the
            // upcoming tail needs a "pinned up next" count on the queue.
            let n = self.items.len() - old;
            self.order.extend(shuffled(n).into_iter().map(|i| i + old));
            return;
        }
        self.order.clear();
        if self.shuffle && self.current.is_some() {
            self.sync_order();
        }
    }

    /// Append the tracks that are not queued yet, in the given order.
    pub fn enqueue(&mut self, tracks: Vec<TrackInfo>) -> AddReport {
        let mut seen: HashSet<PathBuf> = self
            .items
            .iter()
            .map(|t| canon(&mut self.canon, &t.path))
            .collect();
        let mut r = AddReport::default();
        let mut fresh = Vec::new();
        for t in tracks {
            if seen.insert(canon(&mut self.canon, &t.path)) {
                fresh.push(t);
            } else {
                r.already += 1;
            }
        }
        r.added = fresh.len();
        if !fresh.is_empty() {
            self.add(fresh);
        }
        r
    }

    /// Insert tracks right after the current one, in the given order; they play next even
    /// while shuffling. Queued tracks move there instead of being duplicated (the current
    /// track stays put). Appends when nothing is current.
    pub fn play_next(&mut self, tracks: Vec<TrackInfo>) -> AddReport {
        let Some(cur) = self.current.filter(|&c| c < self.items.len()) else {
            return self.enqueue(tracks);
        };
        let cur_key = canon(&mut self.canon, &self.items[cur].path);
        let mut queued: HashMap<PathBuf, usize> = HashMap::new();
        for (i, t) in self.items.iter().enumerate() {
            queued.entry(canon(&mut self.canon, &t.path)).or_insert(i);
        }
        let mut r = AddReport::default();
        let mut seen = HashSet::new();
        let (mut moved, mut batch) = (Vec::new(), Vec::new());
        for t in tracks {
            let k = canon(&mut self.canon, &t.path);
            if k == cur_key || !seen.insert(k.clone()) {
                r.already += 1;
            } else if let Some(&i) = queued.get(&k) {
                moved.push(i);
                batch.push(self.items[i].clone());
                r.moved += 1;
            } else {
                batch.push(t);
                r.added += 1;
            }
        }
        if batch.is_empty() {
            return r;
        }
        self.take(&moved);
        if self.shuffle {
            self.sync_order();
        }
        let Some(cur) = self.current else {
            return r; // the current track is never among `moved`
        };
        let (at, n) = (cur + 1, batch.len());
        self.items.splice(at..at, batch);
        if self.shuffle {
            for i in &mut self.order {
                if *i >= at {
                    *i += n;
                }
            }
            let p = self
                .order
                .iter()
                .position(|&i| i == cur)
                .map_or(self.order.len(), |p| p + 1);
            self.order.splice(p..p, at..at + n);
        } else {
            self.order.clear();
        }
        r
    }

    pub fn replace(&mut self, tracks: Vec<TrackInfo>) {
        self.items = tracks;
        self.current = None;
        self.order.clear();
        self.undo = None;
    }
    pub fn current_track(&self) -> Option<&TrackInfo> {
        self.current.and_then(|i| self.items.get(i))
    }
    /// Remove item; keeps `current` pointing at the same track (None if it was removed).
    /// Not undoable; see `remove_many`.
    pub fn remove(&mut self, index: usize) {
        self.take(&[index]);
    }

    /// Remove `indices` (any order; out of range ignored) and keep them for `undo_remove`
    /// together with `cursor`. Returns how many were removed.
    pub fn remove_many(&mut self, indices: &[usize], cursor: usize, cleared: bool) -> usize {
        let (len, order, current) = (self.items.len(), self.order.clone(), self.current);
        let items = self.take(indices);
        if items.is_empty() {
            return 0;
        }
        let n = items.len();
        let current = current.filter(|c| items.binary_search_by_key(c, |(i, _)| *i).is_ok());
        self.undo = Some(Removal {
            items,
            current,
            order,
            len,
            cursor,
            cleared,
        });
        n
    }

    /// Remove everything except `keep` (the playing track); undoable.
    pub fn clear_except(&mut self, keep: Option<usize>, cursor: usize) -> usize {
        let all: Vec<usize> = (0..self.items.len()).filter(|&i| Some(i) != keep).collect();
        self.remove_many(&all, cursor, true)
    }

    /// Put the last removal back at its original positions (clamped when the queue shrank
    /// since). A removed current track becomes current again unless another one is.
    /// Returns (tracks restored, cursor saved with the removal).
    pub fn undo_remove(&mut self) -> Option<(usize, usize)> {
        let u = self.undo.take()?;
        let n = u.items.len();
        let old = std::mem::take(&mut self.items);
        let unchanged = old.len() + n == u.len;
        let (mut map, mut back_at, mut cur_at) = (Vec::with_capacity(old.len()), Vec::new(), None);
        let mut back = u.items.into_iter().peekable();
        let mut rest = old.into_iter().peekable();
        loop {
            let take_back = match (back.peek(), rest.peek()) {
                (None, None) => break,
                (Some((i, _)), Some(_)) => *i <= self.items.len(),
                (Some(_), None) => true,
                (None, Some(_)) => false,
            };
            if take_back {
                let Some((i, t)) = back.next() else { break };
                if Some(i) == u.current {
                    cur_at = Some(self.items.len());
                }
                back_at.push(self.items.len());
                self.items.push(t);
            } else if let Some(t) = rest.next() {
                map.push(self.items.len());
                self.items.push(t);
            }
        }
        self.current = self.current.and_then(|c| map.get(c).copied()).or(cur_at);
        if !self.shuffle {
            self.order.clear();
        } else if unchanged && u.order.len() == u.len {
            self.order = u.order;
        } else {
            let mut order: Vec<usize> = self
                .order
                .iter()
                .filter_map(|&i| map.get(i).copied())
                .collect();
            order.extend(back_at);
            self.order = order; // a stale length makes `sync_order` reshuffle
        }
        Some((n, u.cursor.min(self.items.len().saturating_sub(1))))
    }

    /// Remove `indices`, keeping `current` and the play order valid. No undo record.
    fn take(&mut self, indices: &[usize]) -> Vec<(usize, TrackInfo)> {
        let n = self.items.len();
        let mut gone = vec![false; n];
        for &i in indices.iter().filter(|&&i| i < n) {
            gone[i] = true;
        }
        if !gone.contains(&true) {
            return Vec::new();
        }
        let mut map = vec![None; n];
        let mut removed = Vec::new();
        for (i, t) in std::mem::take(&mut self.items).into_iter().enumerate() {
            if gone[i] {
                removed.push((i, t));
            } else {
                map[i] = Some(self.items.len());
                self.items.push(t);
            }
        }
        let at = |i: usize| map.get(i).copied().flatten();
        self.current = self.current.and_then(at);
        self.order = self.order.iter().filter_map(|&i| at(i)).collect();
        removed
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

    fn t(name: &str) -> TrackInfo {
        TrackInfo {
            path: PathBuf::from(format!("/nonexistent/roock/{name}.flac")),
            title: name.into(),
            ..Default::default()
        }
    }

    fn q(n: usize) -> Queue {
        let mut q = Queue::default();
        q.add((0..n).map(|i| t(&i.to_string())).collect());
        q
    }

    fn title(q: &Queue) -> &str {
        &q.current_track().unwrap().title
    }

    fn titles(q: &Queue) -> Vec<&str> {
        q.items.iter().map(|t| t.title.as_str()).collect()
    }

    /// Titles in the order playback would visit them from the current track (no repeat).
    fn play_order(q: &mut Queue) -> Vec<String> {
        q.repeat = RepeatMode::Off;
        let mut out = vec![title(q).to_string()];
        while let Some(i) = q.next(false) {
            out.push(q.items[i].title.clone());
        }
        out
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

    #[test]
    fn play_next_inserts_after_current_in_order() {
        let mut q = q(4);
        q.jump(1);
        let r = q.play_next(vec![t("a"), t("b")]);
        assert_eq!(
            r,
            AddReport {
                added: 2,
                ..Default::default()
            }
        );
        assert_eq!(titles(&q), ["0", "1", "a", "b", "2", "3"]);
        assert_eq!((q.current, title(&q)), (Some(1), "1"));
        let next: Vec<_> = q.upcoming(1).map(|t| t.title.as_str()).collect();
        assert_eq!(next, ["a", "b"]);
        // Nothing current: append.
        let mut q = super::tests::q(2);
        q.play_next(vec![t("z")]);
        assert_eq!(titles(&q), ["0", "1", "z"]);
        assert_eq!(q.current, None);
    }

    #[test]
    fn play_next_moves_queued_tracks_instead_of_duplicating() {
        let mut q = q(5);
        q.jump(2);
        // "0" sits before the current track, "4" after it; "2" is the current one.
        let r = q.play_next(vec![t("4"), t("new"), t("0"), t("2"), t("new")]);
        assert_eq!(
            r,
            AddReport {
                added: 1,
                already: 2,
                moved: 2
            }
        );
        assert_eq!(titles(&q), ["1", "2", "4", "new", "0", "3"]);
        assert_eq!((q.current, title(&q)), (Some(1), "2"));
        assert_eq!(play_order(&mut q), ["2", "4", "new", "0", "3"]);
    }

    #[test]
    fn play_next_plays_next_while_shuffling() {
        for _ in 0..20 {
            let mut q = q(12);
            q.jump(5);
            q.toggle_shuffle();
            q.next(false);
            let cur = title(&q).to_string();
            // "5" already played (it was current before `next`): it moves up next.
            q.play_next(vec![t("a"), t("b"), t("5")]);
            assert_eq!(title(&q), cur);
            let next: Vec<_> = q
                .upcoming(q.current.unwrap())
                .map(|t| t.title.clone())
                .collect();
            assert_eq!(next, ["a", "b"]);
            let order = play_order(&mut q);
            assert_eq!(order[..4], [cur.as_str(), "a", "b", "5"]);
            assert_eq!(order.len(), 14);
            // A later append keeps the play-next picks next.
            let mut q2 = super::tests::q(6);
            q2.jump(0);
            q2.toggle_shuffle();
            q2.play_next(vec![t("x")]);
            q2.add(vec![t("y"), t("z")]);
            let order = play_order(&mut q2);
            assert_eq!(order[..2], ["0", "x"]);
            let mut all = order.clone();
            all.sort();
            assert_eq!(all, ["0", "1", "2", "3", "4", "5", "x", "y", "z"]);
        }
    }

    #[test]
    fn enqueue_skips_tracks_already_queued() {
        let mut q = q(3);
        let r = q.enqueue(vec![t("1"), t("a"), t("a"), t("b")]);
        assert_eq!(
            r,
            AddReport {
                added: 2,
                already: 2,
                moved: 0
            }
        );
        assert_eq!(titles(&q), ["0", "1", "2", "a", "b"]);
    }

    #[cfg(unix)]
    #[test]
    fn enqueue_matches_symlinks_by_canonical_path() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.wav");
        std::fs::write(&real, b"x").unwrap();
        let link = dir.path().join("link.wav");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let mut q = Queue::default();
        q.enqueue(vec![TrackInfo::from_path(&real)]);
        let r = q.enqueue(vec![TrackInfo::from_path(&link)]);
        assert_eq!((r.added, r.already), (0, 1));
    }

    #[test]
    fn remove_many_remaps_current_and_undo_restores() {
        let mut q = q(6);
        q.jump(3);
        assert_eq!(q.remove_many(&[4, 0, 2, 9], 4, false), 3);
        assert_eq!(titles(&q), ["1", "3", "5"]);
        assert_eq!((q.current, title(&q)), (Some(1), "3"));
        assert_eq!(q.undo.as_ref().map(Removal::len), Some(3));
        assert_eq!(q.undo_remove(), Some((3, 4)));
        assert_eq!(titles(&q), ["0", "1", "2", "3", "4", "5"]);
        assert_eq!((q.current, title(&q)), (Some(3), "3"));
        assert!(q.undo.is_none(), "one level");
        assert_eq!(q.undo_remove(), None);
    }

    #[test]
    fn undo_single_removal_of_current_track() {
        let mut q = q(4);
        q.jump(2);
        q.remove_many(&[2], 2, false);
        assert_eq!(q.current, None);
        assert_eq!(q.undo.as_ref().map(Removal::first_title), Some("2"));
        assert_eq!(q.undo_remove(), Some((1, 2)));
        assert_eq!(titles(&q), ["0", "1", "2", "3"]);
        assert_eq!(q.current, Some(2), "current restored");
        // Something else became current meanwhile: it stays current.
        q.remove_many(&[2], 2, false);
        q.jump(0);
        q.undo_remove();
        assert_eq!((q.current, title(&q)), (Some(0), "0"));
    }

    #[test]
    fn clear_keeps_current_and_undo_restores() {
        let mut q = q(5);
        q.jump(3);
        assert_eq!(q.clear_except(q.current, 1), 4);
        assert_eq!(titles(&q), ["3"]);
        assert_eq!(q.current, Some(0));
        assert!(q.undo.as_ref().unwrap().cleared);
        assert_eq!(q.undo_remove(), Some((4, 1)));
        assert_eq!(titles(&q), ["0", "1", "2", "3", "4"]);
        assert_eq!(q.current, Some(3));
        // Nothing current: clears everything.
        let mut q = super::tests::q(3);
        assert_eq!(q.clear_except(None, 0), 3);
        assert!(q.items.is_empty());
        q.undo_remove();
        assert_eq!(titles(&q), ["0", "1", "2"]);
    }

    #[test]
    fn undo_after_later_edits_clamps_and_shuffle_stays_valid() {
        let mut q = q(6);
        q.jump(0);
        q.toggle_shuffle();
        q.remove_many(&[1, 5], 0, false);
        q.remove(0); // later edit, not undoable itself
        q.undo_remove();
        // "1" returns to index 1; "5" no longer fits at 5 and lands at the end.
        assert_eq!(titles(&q), ["2", "1", "3", "4", "5"]);
        let mut order = q.order.clone();
        order.sort();
        assert_eq!(order, [0, 1, 2, 3, 4]);
        // Undo with no edits in between restores the exact shuffle order.
        let mut q = super::tests::q(8);
        q.jump(2);
        q.toggle_shuffle();
        let before: Vec<_> = q.order.clone();
        q.remove_many(&[0, 4, 7], 0, false);
        q.undo_remove();
        assert_eq!(q.order, before);
    }
}
