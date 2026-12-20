//! SQLite library: tracks, favorites, history, playlists, session.
//!
//! Paths are references, never copies. Encoding of `tracks.path`: valid UTF-8 paths are
//! stored as TEXT; on unix, non-UTF-8 paths are stored as a BLOB of the raw OS bytes
//! (lossless round-trip). A BLOB can never equal valid UTF-8 TEXT, so `UNIQUE` stays sound.
//! On non-unix platforms paths are stored as lossy UTF-8 TEXT.
//!
//! Search is case-insensitive for all of Unicode: each row carries `search_text`, the
//! Rust-lowercased concatenation of title/artist/album/album_artist/genre/path, matched
//! against the Rust-lowercased query words (SQLite `LIKE` alone folds ASCII only).
//! Sorting by text uses `COLLATE NOCASE`, which folds ASCII only.
//!
//! Rows with `missing = 1` are excluded from every query except `playlist_tracks`,
//! whose result index must equal the playlist position.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};

use crate::library::metadata;
use crate::types::TrackInfo;

/// Current schema version stored in `PRAGMA user_version`.
pub const SCHEMA_VERSION: i64 = 2;
/// Default number of plays kept in `history`.
pub const HISTORY_LIMIT: usize = 5_000;

const SCHEMA_V1: &str = "
CREATE TABLE tracks(
    id INTEGER PRIMARY KEY,
    path TEXT UNIQUE NOT NULL,
    title TEXT NOT NULL,
    artist TEXT, album TEXT, album_artist TEXT,
    track_no INTEGER, disc_no INTEGER, year INTEGER, genre TEXT,
    duration_ms INTEGER, codec TEXT, sample_rate INTEGER, bit_depth INTEGER,
    bitrate_kbps INTEGER, channels INTEGER,
    size INTEGER NOT NULL DEFAULT 0, mtime INTEGER,
    has_cover INTEGER NOT NULL DEFAULT 0,
    added_at INTEGER NOT NULL,
    missing INTEGER NOT NULL DEFAULT 0,
    search_text TEXT NOT NULL DEFAULT ''
);
CREATE INDEX tracks_artist ON tracks(artist);
CREATE INDEX tracks_album ON tracks(album);
CREATE INDEX tracks_genre ON tracks(genre);
CREATE INDEX tracks_title ON tracks(title);
CREATE TABLE favorites(
    track_id INTEGER PRIMARY KEY REFERENCES tracks(id) ON DELETE CASCADE,
    added_at INTEGER NOT NULL
);
CREATE TABLE history(
    id INTEGER PRIMARY KEY,
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    played_at INTEGER NOT NULL
);
CREATE INDEX history_track ON history(track_id);
CREATE TABLE playlists(
    id INTEGER PRIMARY KEY,
    name TEXT UNIQUE NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE playlist_items(
    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    track_id INTEGER NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    PRIMARY KEY(playlist_id, position)
);
CREATE INDEX playlist_items_track ON playlist_items(track_id);
CREATE TABLE session(key TEXT PRIMARY KEY, value TEXT NOT NULL);
";
const SCHEMA_V2: &str = "ALTER TABLE tracks ADD COLUMN title_from_file INTEGER NOT NULL DEFAULT 0;";

const COLS: &str = "path, title, artist, album, album_artist, track_no, disc_no, year, genre, \
     duration_ms, codec, sample_rate, bit_depth, bitrate_kbps, channels, size, has_cover, \
     title_from_file";
const COLS_T: &str = "t.path, t.title, t.artist, t.album, t.album_artist, t.track_no, t.disc_no, \
     t.year, t.genre, t.duration_ms, t.codec, t.sample_rate, t.bit_depth, t.bitrate_kbps, \
     t.channels, t.size, t.has_cover, t.title_from_file";
/// NULLs last, then album/disc/track.
const ALBUM_ORDER: &str = "album IS NULL, album COLLATE NOCASE, disc_no IS NULL, disc_no, \
     track_no IS NULL, track_no, title COLLATE NOCASE";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    #[default]
    Title,
    /// Artist, then album/disc/track.
    Artist,
    /// Album, then disc, then track.
    Album,
    /// Most recently added first.
    Added,
    Duration,
    Path,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumRow {
    pub album: String,
    /// `album_artist`, falling back to `artist`.
    pub artist: Option<String>,
    pub year: Option<i32>,
    pub tracks: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaylistRow {
    pub id: i64,
    pub name: String,
    pub tracks: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Session {
    pub queue: Vec<PathBuf>,
    pub current: Option<usize>,
    pub position_ms: u64,
}

/// `playlist_duplicates` config: what to do when an add finds duplicates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DupMode {
    #[default]
    Ask,
    /// Skip every duplicate silently.
    Skip,
    /// Replace exact duplicates; possible duplicates are skipped (never auto-swap files).
    Replace,
}

impl DupMode {
    pub const NAMES: [&str; 3] = ["ask", "skip", "replace"];

    pub fn parse(s: &str) -> Option<DupMode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "ask" => Some(DupMode::Ask),
            "skip" => Some(DupMode::Skip),
            "replace" => Some(DupMode::Replace),
            _ => None,
        }
    }

    /// Actions for every duplicate of `plan`, or `None` when the user must be asked.
    pub fn actions(self, plan: &AddPlan) -> Option<Vec<DupAction>> {
        let pick = |d: &Dup| match (self, d.kind) {
            (DupMode::Replace, DupKind::Exact) => DupAction::Replace,
            _ => DupAction::Skip,
        };
        match self {
            DupMode::Ask if !plan.dups.is_empty() => None,
            _ => Some(plan.dups.iter().map(pick).collect()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DupKind {
    /// Same file (canonical path).
    Exact,
    /// Different file, same normalized title + artist, durations within ±2 s.
    Possible,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DupAction {
    Skip,
    /// Exact: move the old entry to the end. Possible: swap the file in place.
    Replace,
    /// Possible only: append as a new entry.
    KeepBoth,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dup {
    /// Index into `AddPlan::tracks`.
    pub index: usize,
    pub kind: DupKind,
    /// Position of the matching playlist entry.
    pub position: usize,
}

/// Result of `Library::plan_add`; feed it to `apply_add`.
#[derive(Clone, Debug, PartialEq)]
pub struct AddPlan {
    /// 0 while `create` is set.
    pub playlist: i64,
    /// From `plan_new`: `apply_add` creates this playlist inside its transaction, so a
    /// cancelled add leaves no empty playlist behind.
    pub create: Option<String>,
    /// Batch after in-batch dedupe, in add order.
    pub tracks: Vec<TrackInfo>,
    pub dups: Vec<Dup>,
    /// Tracks dropped because they repeat earlier batch tracks.
    pub batch_dupes: usize,
    /// Files the caller already skipped (unsupported, hidden, unreadable); reported only.
    pub skipped: usize,
    before: Vec<i64>,
}

/// One playlist change, restorable once with `Library::undo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub playlist: i64,
    before: Vec<i64>,
    after: Vec<i64>,
}

impl Snapshot {
    fn new(playlist: i64, before: Vec<i64>, after: Vec<i64>) -> Option<Snapshot> {
        (before != after).then_some(Snapshot {
            playlist,
            before,
            after,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddReport {
    pub added: usize,
    pub skipped: usize,
    pub replaced: usize,
    pub removed: usize,
    /// `None` when nothing changed.
    pub undo: Option<Snapshot>,
}

pub struct Library {
    conn: Connection,
    history_limit: usize,
}

impl Library {
    /// Open or create the DB at `path`. Corrupt/foreign/newer files return `Err`.
    pub fn open(path: &Path) -> Result<Library> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        }
        let conn = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
        conn.busy_timeout(Duration::from_secs(5))?;
        // First real read; fails here for a non-database file.
        let _: String = conn
            .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
            .with_context(|| format!("{} is not a usable SQLite database", path.display()))?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        Self::init(conn)
    }

    pub fn open_in_memory() -> Result<Library> {
        Self::init(Connection::open_in_memory()?)
    }

    /// `<data_dir>/library.db`.
    pub fn default_path() -> Option<PathBuf> {
        crate::config::dirs().map(|d| d.data_dir().join("library.db"))
    }

    fn init(mut conn: Connection) -> Result<Library> {
        conn.pragma_update(None, "foreign_keys", true)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            bail!("library schema v{version} is newer than supported v{SCHEMA_VERSION}");
        }
        let tx = conn.transaction()?;
        if version < 1 {
            tx.execute_batch(SCHEMA_V1)?;
        }
        if version < 2 {
            tx.execute_batch(SCHEMA_V2)?;
            if version == 1 {
                mark_stem_titles(&tx)?;
            }
        }
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        Ok(Library {
            conn,
            history_limit: HISTORY_LIMIT,
        })
    }

    /// Plays kept in history (default [`HISTORY_LIMIT`]).
    pub fn set_history_limit(&mut self, n: usize) {
        self.history_limit = n.max(1);
    }

    // ---------- tracks ----------

    /// Insert or update (by path) in one transaction; clears `missing`.
    /// Returns the number of distinct paths written.
    pub fn upsert_tracks(&mut self, tracks: &[TrackInfo]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let n = upsert_in(&tx, tracks)?;
        tx.commit()?;
        Ok(n)
    }

    pub fn track_count(&self) -> Result<usize> {
        let n: i64 =
            self.conn
                .query_row("SELECT count(*) FROM tracks WHERE missing = 0", [], |r| {
                    r.get(0)
                })?;
        Ok(n as usize)
    }

    pub fn all_tracks(&self, sort: SortKey) -> Result<Vec<TrackInfo>> {
        let order = match sort {
            SortKey::Title => "title COLLATE NOCASE, path".to_owned(),
            SortKey::Artist => format!("artist IS NULL, artist COLLATE NOCASE, {ALBUM_ORDER}"),
            SortKey::Album => format!("{ALBUM_ORDER}, path"),
            SortKey::Added => "added_at DESC, id DESC".to_owned(),
            SortKey::Duration => "duration_ms IS NULL, duration_ms, title COLLATE NOCASE".into(),
            SortKey::Path => "path".to_owned(),
        };
        self.tracks_where("1", [], &order)
    }

    /// Words are AND-ed; each matches title/artist/album/album_artist/genre/path
    /// as a case-insensitive substring. `%`, `_` and `\` are literal.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<TrackInfo>> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(|w| format!("%{}%", like_escape(&w.to_lowercase())))
            .collect();
        let mut cond = "1".to_owned();
        for _ in &words {
            cond.push_str(" AND search_text LIKE ? ESCAPE '\\'");
        }
        let sql = format!(
            "SELECT {COLS} FROM tracks WHERE missing = 0 AND {cond} \
             ORDER BY title COLLATE NOCASE, path LIMIT {}",
            limit.min(i64::MAX as usize)
        );
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st.query_map(params_from_iter(words.iter()), row_to_track)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn tracks_by_artist(&self, artist: &str) -> Result<Vec<TrackInfo>> {
        self.tracks_where("artist = ?1", [Value::from(artist.to_owned())], ALBUM_ORDER)
    }

    /// `album_artist` matches `AlbumRow::artist` (album_artist falling back to artist);
    /// `None` matches albums with neither.
    pub fn tracks_by_album(
        &self,
        album: &str,
        album_artist: Option<&str>,
    ) -> Result<Vec<TrackInfo>> {
        self.tracks_where(
            "album = ?1 AND coalesce(album_artist, artist) IS ?2",
            [
                Value::from(album.to_owned()),
                Value::from(album_artist.map(str::to_owned)),
            ],
            ALBUM_ORDER,
        )
    }

    pub fn tracks_by_genre(&self, genre: &str) -> Result<Vec<TrackInfo>> {
        self.tracks_where(
            "genre = ?1",
            [Value::from(genre.to_owned())],
            "artist COLLATE NOCASE, album COLLATE NOCASE, disc_no, track_no, title",
        )
    }

    /// All tracks under `dir` (recursive). Exact byte prefix compare, so no LIKE escaping
    /// or case folding applies.
    pub fn tracks_in_folder(&self, dir: &Path) -> Result<Vec<TrackInfo>> {
        let mut prefix = path_bytes(dir);
        let sep = std::path::MAIN_SEPARATOR as u8;
        while prefix.len() > 1 && prefix.last() == Some(&sep) {
            prefix.pop();
        }
        if prefix.last() != Some(&sep) {
            prefix.push(sep);
        }
        let len = prefix.len() as i64;
        self.tracks_where(
            "substr(CAST(path AS BLOB), 1, ?1) = ?2",
            [Value::Integer(len), Value::Blob(prefix)],
            "path",
        )
    }

    // ---------- aggregates ----------

    pub fn artists(&self) -> Result<Vec<(String, usize)>> {
        self.counts("artist")
    }

    pub fn genres(&self) -> Result<Vec<(String, usize)>> {
        self.counts("genre")
    }

    fn counts(&self, col: &str) -> Result<Vec<(String, usize)>> {
        let sql = format!(
            "SELECT {col}, count(*) FROM tracks WHERE missing = 0 AND {col} IS NOT NULL \
             GROUP BY {col} ORDER BY {col} COLLATE NOCASE"
        );
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn albums(&self) -> Result<Vec<AlbumRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT album, coalesce(album_artist, artist) AS aa, max(year), count(*) \
             FROM tracks WHERE missing = 0 AND album IS NOT NULL \
             GROUP BY album, aa ORDER BY album COLLATE NOCASE, aa COLLATE NOCASE",
        )?;
        let rows = st.query_map([], |r| {
            Ok(AlbumRow {
                album: r.get(0)?,
                artist: r.get(1)?,
                year: r.get(2)?,
                tracks: r.get::<_, i64>(3)? as usize,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Parent directories with their direct track counts, sorted by path.
    pub fn folders(&self) -> Result<Vec<(PathBuf, usize)>> {
        let mut st = self
            .conn
            .prepare_cached("SELECT path FROM tracks WHERE missing = 0")?;
        let mut map: BTreeMap<PathBuf, usize> = BTreeMap::new();
        for p in st.query_map([], |r| path_from_ref(r.get_ref(0)?))? {
            if let Some(parent) = p?.parent() {
                *map.entry(parent.to_path_buf()).or_default() += 1;
            }
        }
        Ok(map.into_iter().collect())
    }

    // ---------- favorites / history ----------

    pub fn set_favorite(&mut self, path: &Path, fav: bool) -> Result<()> {
        if fav {
            let id = self.ensure_ids(&[path.to_path_buf()], metadata::read_track)?[0];
            self.conn.execute(
                "INSERT OR IGNORE INTO favorites(track_id, added_at) VALUES (?1, ?2)",
                params![id, now()],
            )?;
        } else if let Some(id) = self.track_id(path)? {
            self.conn
                .execute("DELETE FROM favorites WHERE track_id = ?1", [id])?;
        }
        Ok(())
    }

    pub fn is_favorite(&self, path: &Path) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM favorites f JOIN tracks t ON t.id = f.track_id WHERE t.path = ?1",
                [path_value(path)],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// Returns the new state.
    pub fn toggle_favorite(&mut self, path: &Path) -> Result<bool> {
        let fav = !self.is_favorite(path)?;
        self.set_favorite(path, fav)?;
        Ok(fav)
    }

    /// Most recently favorited first.
    pub fn favorites(&self) -> Result<Vec<TrackInfo>> {
        self.tracks_join(
            "JOIN favorites f ON f.track_id = t.id",
            "f.added_at DESC, f.rowid DESC",
            [],
        )
    }

    /// Append a play; unknown paths are added from `TrackInfo::from_path` first.
    pub fn record_play(&mut self, path: &Path) -> Result<()> {
        let id = self.ensure_ids(&[path.to_path_buf()], |p| TrackInfo::from_path(p))?[0];
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO history(track_id, played_at) VALUES (?1, ?2)",
            params![id, now()],
        )?;
        tx.execute(
            "DELETE FROM history WHERE id <= \
             (SELECT id FROM history ORDER BY id DESC LIMIT 1 OFFSET ?1)",
            [self.history_limit as i64],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Distinct tracks, most recently played first.
    pub fn recent(&self, limit: usize) -> Result<Vec<TrackInfo>> {
        self.tracks_join(
            "JOIN (SELECT track_id, max(id) AS last FROM history GROUP BY track_id) h \
             ON h.track_id = t.id",
            "h.last DESC LIMIT ?1",
            [Value::Integer(limit.min(i64::MAX as usize) as i64)],
        )
    }

    /// Total plays stored in history.
    pub fn history_len(&self) -> Result<usize> {
        let n: i64 = self
            .conn
            .query_row("SELECT count(*) FROM history", [], |r| r.get(0))?;
        Ok(n as usize)
    }

    // ---------- missing files ----------

    /// Flag rows whose file is gone (and unflag ones that came back).
    /// Returns the number of rows now missing. Never touches files.
    pub fn refresh_missing(&mut self) -> Result<usize> {
        let rows: Vec<(i64, PathBuf, bool)> = {
            let mut st = self.conn.prepare("SELECT id, path, missing FROM tracks")?;
            st.query_map([], |r| {
                Ok((r.get(0)?, path_from_ref(r.get_ref(1)?)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?
        };
        let tx = self.conn.transaction()?;
        let mut missing = 0;
        {
            let mut st = tx.prepare("UPDATE tracks SET missing = ?2 WHERE id = ?1")?;
            for (id, path, was) in rows {
                let gone = !path.exists();
                missing += gone as usize;
                if gone != was {
                    st.execute(params![id, gone])?;
                }
            }
        }
        tx.commit()?;
        Ok(missing)
    }

    /// Delete missing rows (cascades to favorites/history/playlist items). Returns count.
    pub fn purge_missing(&mut self) -> Result<usize> {
        let tx = self.conn.transaction()?;
        let n = tx.execute("DELETE FROM tracks WHERE missing = 1", [])?;
        if n > 0 {
            let ids: Vec<i64> = tx
                .prepare("SELECT id FROM playlists")?
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in ids {
                let items = playlist_ids(&tx, id)?;
                write_playlist(&tx, id, &items)?;
            }
        }
        tx.commit()?;
        Ok(n)
    }

    // ---------- playlists ----------

    pub fn create_playlist(&mut self, name: &str) -> Result<i64> {
        insert_playlist(&self.conn, name)
    }

    pub fn rename_playlist(&mut self, id: i64, name: &str) -> Result<()> {
        let name = valid_name(name)?;
        let n = self
            .conn
            .execute(
                "UPDATE playlists SET name = ?2 WHERE id = ?1",
                params![id, name],
            )
            .with_context(|| format!("rename playlist to '{name}'"))?;
        if n == 0 {
            bail!("no playlist {id}");
        }
        Ok(())
    }

    /// Deletes the playlist and its items; tracks stay.
    pub fn delete_playlist(&mut self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn playlists(&self) -> Result<Vec<PlaylistRow>> {
        let mut st = self.conn.prepare_cached(
            "SELECT p.id, p.name, count(i.track_id) FROM playlists p \
             LEFT JOIN playlist_items i ON i.playlist_id = p.id \
             GROUP BY p.id ORDER BY p.name COLLATE NOCASE",
        )?;
        let rows = st.query_map([], |r| {
            Ok(PlaylistRow {
                id: r.get(0)?,
                name: r.get(1)?,
                tracks: r.get::<_, i64>(2)? as usize,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// In playlist order; index == position. Includes missing tracks.
    pub fn playlist_tracks(&self, id: i64) -> Result<Vec<TrackInfo>> {
        let sql = format!(
            "SELECT {COLS_T} FROM playlist_items i JOIN tracks t ON t.id = i.track_id \
             WHERE i.playlist_id = ?1 ORDER BY i.position"
        );
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st.query_map([id], row_to_track)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Append; unknown paths are added from `metadata::read_track`. Returns count added.
    pub fn add_to_playlist(&mut self, id: i64, paths: &[PathBuf]) -> Result<usize> {
        self.playlist_exists(id)?;
        let ids = self.ensure_ids(paths, metadata::read_track)?;
        let tx = self.conn.transaction()?;
        let mut items = playlist_ids(&tx, id)?;
        items.extend(&ids);
        write_playlist(&tx, id, &items)?;
        tx.commit()?;
        Ok(ids.len())
    }

    /// Classify `tracks` against playlist `id` without writing. The batch is deduped by
    /// canonical path first (first occurrence kept); duplicates are listed in batch order.
    pub fn plan_add(&self, id: i64, tracks: Vec<TrackInfo>) -> Result<AddPlan> {
        self.playlist_exists(id)?;
        let before = playlist_ids(&self.conn, id)?;
        Ok(Self::classify(
            id,
            before,
            &self.playlist_tracks(id)?,
            tracks,
        ))
    }

    /// `plan_add` for a playlist `name` that does not exist yet. Writes nothing; `apply_add`
    /// creates the playlist.
    pub fn plan_new(&self, name: &str, tracks: Vec<TrackInfo>) -> Result<AddPlan> {
        let mut p = Self::classify(0, Vec::new(), &[], tracks);
        p.create = Some(valid_name(name)?.to_owned());
        Ok(p)
    }

    fn classify(
        id: i64,
        before: Vec<i64>,
        existing: &[TrackInfo],
        tracks: Vec<TrackInfo>,
    ) -> AddPlan {
        let mut exact: HashMap<PathBuf, usize> = HashMap::new();
        let mut by_tag: HashMap<(String, String), Vec<usize>> = HashMap::new();
        for (pos, t) in existing.iter().enumerate() {
            exact.entry(canonical(&t.path)).or_insert(pos);
            if let Some(k) = tag_key(t) {
                by_tag.entry(k).or_default().push(pos);
            }
        }
        let mut seen = HashSet::new();
        let mut batch = Vec::with_capacity(tracks.len());
        let mut dups = Vec::new();
        let mut batch_dupes = 0;
        for t in tracks {
            let key = canonical(&t.path);
            if !seen.insert(key.clone()) {
                batch_dupes += 1;
                continue;
            }
            let hit = match exact.get(&key) {
                Some(&pos) => Some((DupKind::Exact, pos)),
                None => tag_key(&t)
                    .and_then(|k| by_tag.get(&k))
                    .and_then(|v| {
                        v.iter()
                            .copied()
                            .find(|&p| close_durations(existing[p].duration, t.duration))
                    })
                    .map(|pos| (DupKind::Possible, pos)),
            };
            if let Some((kind, position)) = hit {
                dups.push(Dup {
                    index: batch.len(),
                    kind,
                    position,
                });
            }
            batch.push(t);
        }
        AddPlan {
            playlist: id,
            create: None,
            tracks: batch,
            dups,
            batch_dupes,
            skipped: 0,
            before,
        }
    }

    /// Write `plan` in one transaction. `actions[i]` applies to `plan.dups[i]` (missing = skip).
    /// Fails without changes if the playlist was edited since `plan_add`.
    pub fn apply_add(&mut self, plan: &AddPlan, actions: &[DupAction]) -> Result<AddReport> {
        let tx = self.conn.transaction()?;
        let pl = match &plan.create {
            Some(name) => insert_playlist(&tx, name)?,
            None => plan.playlist,
        };
        let before = playlist_ids(&tx, pl)?;
        if before != plan.before {
            bail!("playlist changed since the duplicate check; try again");
        }
        let ids = ids_in(&tx, &plan.tracks)?;
        let dup_at: HashMap<usize, (&Dup, DupAction)> = plan
            .dups
            .iter()
            .enumerate()
            .map(|(i, d)| {
                (
                    d.index,
                    (d, actions.get(i).copied().unwrap_or(DupAction::Skip)),
                )
            })
            .collect();
        let mut items: Vec<Option<i64>> = before.iter().copied().map(Some).collect();
        let mut used = HashSet::new();
        let mut append = Vec::new();
        let mut r = AddReport {
            skipped: plan.skipped + plan.batch_dupes,
            ..Default::default()
        };
        for (i, &id) in ids.iter().enumerate() {
            let Some(&(d, action)) = dup_at.get(&i) else {
                append.push(id);
                r.added += 1;
                continue;
            };
            match (d.kind, action) {
                (_, DupAction::Skip) | (DupKind::Exact, DupAction::KeepBoth) => r.skipped += 1,
                (DupKind::Exact, DupAction::Replace) => {
                    if used.insert(d.position) {
                        items[d.position] = None;
                        append.push(id);
                        r.replaced += 1;
                    } else {
                        r.skipped += 1;
                    }
                }
                (DupKind::Possible, DupAction::Replace) if used.insert(d.position) => {
                    items[d.position] = Some(id);
                    r.replaced += 1;
                }
                // Keep both, or an earlier batch track already took this entry: keep both
                // rather than lose one.
                (DupKind::Possible, _) => {
                    append.push(id);
                    r.added += 1;
                }
            }
        }
        let after: Vec<i64> = items.into_iter().flatten().chain(append).collect();
        write_playlist(&tx, pl, &after)?;
        tx.commit()?;
        r.undo = Snapshot::new(pl, before, after);
        Ok(r)
    }

    /// Replace every item of `id` with `tracks` (deduped by canonical path) in one transaction.
    pub fn replace_playlist(&mut self, id: i64, tracks: &[TrackInfo]) -> Result<AddReport> {
        self.playlist_exists(id)?;
        let mut seen = HashSet::new();
        let batch: Vec<TrackInfo> = tracks
            .iter()
            .filter(|t| seen.insert(canonical(&t.path)))
            .cloned()
            .collect();
        let tx = self.conn.transaction()?;
        let before = playlist_ids(&tx, id)?;
        let after = ids_in(&tx, &batch)?;
        write_playlist(&tx, id, &after)?;
        tx.commit()?;
        Ok(AddReport {
            added: after.len(),
            skipped: tracks.len() - batch.len(),
            removed: before.len(),
            undo: Snapshot::new(id, before, after),
            ..Default::default()
        })
    }

    /// Positions of exact duplicates (same canonical path as an earlier item).
    pub fn duplicate_positions(&self, id: i64) -> Result<Vec<usize>> {
        let mut seen = HashSet::new();
        Ok(self
            .playlist_tracks(id)?
            .iter()
            .enumerate()
            .filter(|(_, t)| !seen.insert(canonical(&t.path)))
            .map(|(i, _)| i)
            .collect())
    }

    /// Remove exact duplicates, keeping each file's first occurrence.
    pub fn remove_duplicates(&mut self, id: i64) -> Result<AddReport> {
        self.playlist_exists(id)?;
        let drop: HashSet<usize> = self.duplicate_positions(id)?.into_iter().collect();
        let tx = self.conn.transaction()?;
        let before = playlist_ids(&tx, id)?;
        let after: Vec<i64> = before
            .iter()
            .enumerate()
            .filter(|(i, _)| !drop.contains(i))
            .map(|(_, &t)| t)
            .collect();
        write_playlist(&tx, id, &after)?;
        tx.commit()?;
        Ok(AddReport {
            removed: before.len() - after.len(),
            undo: Snapshot::new(id, before, after),
            ..Default::default()
        })
    }

    /// Restore the item list from before the change in `s`. Refuses if the playlist was
    /// edited since (its items no longer match the state right after that change).
    pub fn undo(&mut self, s: &Snapshot) -> Result<()> {
        let tx = self.conn.transaction()?;
        if playlist_ids(&tx, s.playlist)? != s.after {
            bail!("playlist changed since");
        }
        write_playlist(&tx, s.playlist, &s.before)?;
        tx.commit()?;
        Ok(())
    }

    pub fn remove_from_playlist(&mut self, id: i64, position: usize) -> Result<()> {
        self.edit_playlist(id, |items| {
            if position >= items.len() {
                bail!("position {position} out of range ({})", items.len());
            }
            items.remove(position);
            Ok(())
        })
    }

    pub fn move_in_playlist(&mut self, id: i64, from: usize, to: usize) -> Result<()> {
        self.edit_playlist(id, |items| {
            if from >= items.len() || to >= items.len() {
                bail!("move {from}->{to} out of range ({})", items.len());
            }
            let t = items.remove(from);
            items.insert(to, t);
            Ok(())
        })
    }

    fn edit_playlist(
        &mut self,
        id: i64,
        f: impl FnOnce(&mut Vec<i64>) -> Result<()>,
    ) -> Result<()> {
        self.playlist_exists(id)?;
        let tx = self.conn.transaction()?;
        let mut items = playlist_ids(&tx, id)?;
        f(&mut items)?;
        write_playlist(&tx, id, &items)?;
        tx.commit()?;
        Ok(())
    }

    fn playlist_exists(&self, id: i64) -> Result<()> {
        self.conn
            .query_row("SELECT 1 FROM playlists WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .with_context(|| format!("no playlist {id}"))
    }

    // ---------- session ----------

    /// ponytail: TOML encoding; non-UTF-8 queue paths make this return Err.
    /// Upgrade path: encode paths like `tracks.path` if that ever matters.
    pub fn save_session(&mut self, s: &Session) -> Result<()> {
        let value = toml::to_string(s).context("serialize session")?;
        self.conn.execute(
            "INSERT INTO session(key, value) VALUES ('session', ?1) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [value],
        )?;
        Ok(())
    }

    /// `None` when absent, unreadable or corrupt.
    pub fn load_session(&self) -> Option<Session> {
        let v: String = self
            .conn
            .query_row("SELECT value FROM session WHERE key = 'session'", [], |r| {
                r.get(0)
            })
            .ok()?;
        toml::from_str(&v)
            .inspect_err(|e| tracing::warn!("ignoring corrupt session: {e}"))
            .ok()
    }

    // ---------- helpers ----------

    fn track_id(&self, path: &Path) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id FROM tracks WHERE path = ?1",
                [path_value(path)],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Ids for `paths` in order, inserting unknown ones via `read`.
    fn ensure_ids(&mut self, paths: &[PathBuf], read: fn(&Path) -> TrackInfo) -> Result<Vec<i64>> {
        let unknown: Vec<TrackInfo> = paths
            .iter()
            .filter(|p| matches!(self.track_id(p), Ok(None)))
            .map(|p| read(p))
            .collect();
        if !unknown.is_empty() {
            self.upsert_tracks(&unknown)?;
        }
        paths
            .iter()
            .map(|p| {
                self.track_id(p)?
                    .with_context(|| format!("track not stored: {}", p.display()))
            })
            .collect()
    }

    fn tracks_where<const N: usize>(
        &self,
        cond: &str,
        args: [Value; N],
        order: &str,
    ) -> Result<Vec<TrackInfo>> {
        let sql =
            format!("SELECT {COLS} FROM tracks WHERE missing = 0 AND ({cond}) ORDER BY {order}");
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st.query_map(params_from_iter(args), row_to_track)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn tracks_join<const N: usize>(
        &self,
        join: &str,
        order: &str,
        args: [Value; N],
    ) -> Result<Vec<TrackInfo>> {
        let sql =
            format!("SELECT {COLS_T} FROM tracks t {join} WHERE t.missing = 0 ORDER BY {order}");
        let mut st = self.conn.prepare_cached(&sql)?;
        let rows = st.query_map(params_from_iter(args), row_to_track)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

fn upsert_in(conn: &Connection, tracks: &[TrackInfo]) -> Result<usize> {
    let mut st = conn.prepare_cached(
        "INSERT INTO tracks(path, title, artist, album, album_artist, track_no, disc_no, year, \
         genre, duration_ms, codec, sample_rate, bit_depth, bitrate_kbps, channels, size, \
         has_cover, mtime, added_at, search_text, title_from_file) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21) \
         ON CONFLICT(path) DO UPDATE SET title=excluded.title, artist=excluded.artist, \
         album=excluded.album, album_artist=excluded.album_artist, track_no=excluded.track_no, \
         disc_no=excluded.disc_no, year=excluded.year, genre=excluded.genre, \
         duration_ms=excluded.duration_ms, codec=excluded.codec, \
         sample_rate=excluded.sample_rate, bit_depth=excluded.bit_depth, \
         bitrate_kbps=excluded.bitrate_kbps, channels=excluded.channels, size=excluded.size, \
         has_cover=excluded.has_cover, mtime=excluded.mtime, \
         search_text=excluded.search_text, title_from_file=excluded.title_from_file, missing=0",
    )?;
    let added = now();
    let mut seen = HashSet::new();
    for t in tracks.iter().rev() {
        // Last occurrence of a path wins.
        if !seen.insert(&t.path) {
            continue;
        }
        let mtime = std::fs::metadata(&t.path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);
        st.execute(params![
            path_value(&t.path),
            t.title,
            t.artist,
            t.album,
            t.album_artist,
            t.track_no,
            t.disc_no,
            t.year,
            t.genre,
            t.duration
                .map(|d| d.as_millis().min(i64::MAX as u128) as i64),
            t.codec,
            t.sample_rate,
            t.bit_depth,
            t.bitrate_kbps,
            t.channels,
            t.size.min(i64::MAX as u64) as i64,
            t.has_cover,
            mtime,
            added,
            search_text(t),
            t.title_from_file,
        ])?;
    }
    Ok(seen.len())
}

fn search_text(t: &TrackInfo) -> String {
    let mut s = t.title.to_lowercase();
    for f in [&t.artist, &t.album, &t.album_artist, &t.genre]
        .into_iter()
        .flatten()
    {
        s.push('\u{1f}');
        s.push_str(&f.to_lowercase());
    }
    s.push('\u{1f}');
    s.push_str(&t.path.to_string_lossy().to_lowercase());
    s
}

fn row_to_track(r: &Row) -> rusqlite::Result<TrackInfo> {
    Ok(TrackInfo {
        path: path_from_ref(r.get_ref(0)?)?,
        title: r.get(1)?,
        artist: r.get(2)?,
        album: r.get(3)?,
        album_artist: r.get(4)?,
        track_no: r.get(5)?,
        disc_no: r.get(6)?,
        year: r.get(7)?,
        genre: r.get(8)?,
        duration: r
            .get::<_, Option<i64>>(9)?
            .map(|ms| Duration::from_millis(ms.max(0) as u64)),
        codec: r.get(10)?,
        sample_rate: r.get(11)?,
        bit_depth: r.get(12)?,
        bitrate_kbps: r.get(13)?,
        channels: r.get(14)?,
        size: r.get::<_, i64>(15)?.max(0) as u64,
        has_cover: r.get(16)?,
        title_from_file: r.get(17)?,
    })
}

/// v1 rows carry no tag flag: a title equal to the file stem counts as untagged until a
/// rescan re-reads the file.
fn mark_stem_titles(conn: &Connection) -> Result<()> {
    let rows: Vec<(i64, PathBuf, String)> = conn
        .prepare("SELECT id, path, title FROM tracks")?
        .query_map([], |r| {
            Ok((r.get(0)?, path_from_ref(r.get_ref(1)?)?, r.get(2)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut st = conn.prepare("UPDATE tracks SET title_from_file = 1 WHERE id = ?1")?;
    for (id, path, title) in rows {
        if path
            .file_stem()
            .is_some_and(|s| s.to_string_lossy() == title)
        {
            st.execute([id])?;
        }
    }
    Ok(())
}

fn playlist_ids(conn: &Connection, id: i64) -> Result<Vec<i64>> {
    let mut st = conn.prepare_cached(
        "SELECT track_id FROM playlist_items WHERE playlist_id = ?1 ORDER BY position",
    )?;
    let rows = st.query_map([id], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Rewrite positions 0..n contiguously (caller holds a transaction).
fn write_playlist(conn: &Connection, id: i64, items: &[i64]) -> Result<()> {
    conn.execute("DELETE FROM playlist_items WHERE playlist_id = ?1", [id])?;
    let mut st = conn.prepare_cached(
        "INSERT INTO playlist_items(playlist_id, position, track_id) VALUES (?1, ?2, ?3)",
    )?;
    for (pos, track) in items.iter().enumerate() {
        st.execute(params![id, pos as i64, track])?;
    }
    Ok(())
}

fn valid_name(name: &str) -> Result<&str> {
    let name = name.trim();
    if name.is_empty() {
        bail!("playlist name is empty");
    }
    Ok(name)
}

fn insert_playlist(conn: &Connection, name: &str) -> Result<i64> {
    let name = valid_name(name)?;
    conn.execute(
        "INSERT INTO playlists(name, created_at) VALUES (?1, ?2)",
        params![name, now()],
    )
    .with_context(|| format!("create playlist '{name}'"))?;
    Ok(conn.last_insert_rowid())
}

/// Track ids for `tracks` in order, inserting unknown (or missing-flagged) paths first.
fn ids_in(conn: &Connection, tracks: &[TrackInfo]) -> Result<Vec<i64>> {
    let lookup = |p: &Path| -> Result<Option<(i64, bool)>> {
        Ok(conn
            .prepare_cached("SELECT id, missing FROM tracks WHERE path = ?1")?
            .query_row([path_value(p)], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    };
    let mut fresh = Vec::new();
    for t in tracks {
        if !matches!(lookup(&t.path)?, Some((_, false))) {
            fresh.push(t.clone());
        }
    }
    if !fresh.is_empty() {
        upsert_in(conn, &fresh)?;
    }
    tracks
        .iter()
        .map(|t| {
            lookup(&t.path)?
                .map(|(id, _)| id)
                .with_context(|| format!("track not stored: {}", t.path.display()))
        })
        .collect()
}

/// Symlinks and `..` resolved; the path itself when that fails (missing file).
fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Trimmed, whitespace-collapsed, lowercased.
fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// (title, artist) for possible-duplicate matching; `None` when either is missing.
/// A file-stem fallback title counts as missing.
fn tag_key(t: &TrackInfo) -> Option<(String, String)> {
    if t.title_from_file {
        return None;
    }
    let title = norm(&t.title);
    let artist = norm(t.artist.as_deref()?);
    (!title.is_empty() && !artist.is_empty()).then_some((title, artist))
}

/// Within ±2 s, or unknown on either side.
fn close_durations(a: Option<Duration>, b: Option<Duration>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.abs_diff(b) <= Duration::from_secs(2),
        _ => true,
    }
}

fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// TEXT for UTF-8 paths, BLOB of raw bytes otherwise (unix).
fn path_value(p: &Path) -> Value {
    match p.to_str() {
        Some(s) => Value::Text(s.to_owned()),
        None => Value::Blob(path_bytes(p)),
    }
}

#[cfg(unix)]
fn path_bytes(p: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    p.as_os_str().as_bytes().to_vec()
}

#[cfg(not(unix))]
fn path_bytes(p: &Path) -> Vec<u8> {
    p.to_string_lossy().into_owned().into_bytes()
}

fn path_from_ref(v: ValueRef) -> rusqlite::Result<PathBuf> {
    match v {
        ValueRef::Text(b) => Ok(PathBuf::from(String::from_utf8_lossy(b).into_owned())),
        #[cfg(unix)]
        ValueRef::Blob(b) => {
            use std::os::unix::ffi::OsStrExt;
            Ok(PathBuf::from(std::ffi::OsStr::from_bytes(b)))
        }
        #[cfg(not(unix))]
        ValueRef::Blob(b) => Ok(PathBuf::from(String::from_utf8_lossy(b).into_owned())),
        other => Err(rusqlite::Error::FromSqlConversionFailure(
            0,
            other.data_type(),
            "path is not TEXT or BLOB".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_escape_escapes_wildcards() {
        assert_eq!(like_escape(r"100%a_b\c"), r"100\%a\_b\\c");
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_path_round_trips() {
        use std::os::unix::ffi::OsStrExt;
        let p = PathBuf::from(std::ffi::OsStr::from_bytes(b"/music/caf\xe9.mp3"));
        let mut lib = Library::open_in_memory().unwrap();
        lib.upsert_tracks(&[TrackInfo::from_path(&p)]).unwrap();
        lib.upsert_tracks(&[TrackInfo::from_path(&p)]).unwrap();
        assert_eq!(lib.all_tracks(SortKey::Path).unwrap()[0].path, p);
        assert_eq!(lib.track_count().unwrap(), 1);
        assert_eq!(lib.tracks_in_folder(Path::new("/music")).unwrap().len(), 1);
        assert_eq!(lib.folders().unwrap()[0].0, PathBuf::from("/music"));
    }
}
