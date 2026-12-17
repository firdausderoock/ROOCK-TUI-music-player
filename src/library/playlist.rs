//! M3U/M3U8 import/export (library-owned).
//!
//! Non-UTF-8 paths are written lossily: M3U is a text format.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::types::{TrackInfo, is_audio_path};

/// Read playlist entries. Relative entries resolve against the playlist's folder;
/// `file://` URLs are percent-decoded; other URLs (http, …) are skipped (offline).
/// `.m3u8` is UTF-8; `.m3u` is UTF-8 with a Latin-1 fallback.
pub fn read_m3u(path: &Path) -> Result<Vec<PathBuf>> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let is_m3u8 = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("m3u8"));
    let text = match std::str::from_utf8(bytes) {
        Ok(s) => s.to_owned(),
        Err(_) if is_m3u8 => String::from_utf8_lossy(bytes).into_owned(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(), // Latin-1
    };
    let base = path.parent().unwrap_or(Path::new(""));
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let entry = if let Some(rest) = strip_prefix_ci(line, "file://") {
            file_url_path(rest)
        } else if line.contains("://") {
            continue;
        } else {
            PathBuf::from(line)
        };
        out.push(if entry.is_absolute() {
            entry
        } else {
            base.join(entry)
        });
    }
    Ok(out)
}

/// Write `#EXTM3U` + `#EXTINF` entries as UTF-8, atomically (temp file + rename).
/// Refuses audio-file targets.
pub fn write_m3u(path: &Path, tracks: &[TrackInfo], relative_to_playlist_dir: bool) -> Result<()> {
    if is_audio_path(path) {
        bail!(
            "refusing to write a playlist over audio file {}",
            path.display()
        );
    }
    let dir = path.parent().unwrap_or(Path::new(""));
    let mut s = String::from("#EXTM3U\n");
    for t in tracks {
        let secs = t.duration.map_or(-1, |d| d.as_secs_f64().round() as i64);
        let label = match &t.artist {
            Some(a) => format!("{a} - {}", t.title),
            None => t.title.clone(),
        };
        let label = label.replace(['\r', '\n'], " ");
        s.push_str(&format!("#EXTINF:{secs},{label}\n"));
        let p = relative_to_playlist_dir
            .then(|| relative(&t.path, dir))
            .flatten()
            .unwrap_or_else(|| t.path.clone());
        let p = p.to_string_lossy();
        if p.starts_with('#') {
            s.push_str("./");
        }
        s.push_str(&p);
        s.push('\n');
    }
    let name = path.file_name().context("playlist path has no file name")?;
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    std::fs::write(&tmp, s).with_context(|| format!("write {}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        anyhow::Error::new(e).context(format!("replace {}", path.display()))
    })
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

/// `rest` is the URL after `file://`: `[localhost]/abs/path` with %XX escapes.
fn file_url_path(rest: &str) -> PathBuf {
    let rest = strip_prefix_ci(rest, "localhost").unwrap_or(rest);
    let raw = rest.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let hex = raw
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        match (raw[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(b)) => {
                bytes.push(b);
                i += 3;
            }
            (b, _) => {
                bytes.push(b);
                i += 1;
            }
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        PathBuf::from(std::ffi::OsStr::from_bytes(&bytes))
    }
    #[cfg(not(unix))]
    {
        let s = String::from_utf8_lossy(&bytes).into_owned();
        // file:///C:/x -> C:/x
        let s = match s.as_bytes() {
            [b'/', _, b':', ..] => s[1..].to_owned(),
            _ => s,
        };
        PathBuf::from(s)
    }
}

/// Lexical relative path from `base` dir to `path`; `None` if not both absolute
/// or on different roots (e.g. Windows drives).
fn relative(path: &Path, base: &Path) -> Option<PathBuf> {
    if !path.is_absolute() || !base.is_absolute() {
        return None;
    }
    let p: Vec<Component> = path.components().collect();
    let b: Vec<Component> = base.components().collect();
    let common = p.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if common == 0 {
        return None;
    }
    let mut out = PathBuf::new();
    for _ in common..b.len() {
        out.push("..");
    }
    out.extend(&p[common..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn relative_paths() {
        let r = |p: &str, b: &str| relative(Path::new(p), Path::new(b));
        assert_eq!(r("/m/a/x.mp3", "/m/a"), Some("x.mp3".into()));
        assert_eq!(r("/m/b/x.mp3", "/m/a"), Some("../b/x.mp3".into()));
        assert_eq!(r("/x.mp3", "/m/a"), Some("../../x.mp3".into()));
        assert_eq!(r("x.mp3", "/m"), None);
    }

    #[cfg(unix)]
    #[test]
    fn file_url_decoding() {
        assert_eq!(
            file_url_path("/a%20b/%C3%B8.mp3"),
            PathBuf::from("/a b/ø.mp3")
        );
        assert_eq!(
            file_url_path("localhost/a/100%.mp3"),
            PathBuf::from("/a/100%.mp3")
        );
    }
}
