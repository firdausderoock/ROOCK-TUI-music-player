//! Tag/property reading via lofty. Public API is the stable interface.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use lofty::config::ParseOptions;
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::mp4::{Mp4Codec, Mp4File};
use lofty::picture::PictureType;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag};

use crate::types::TrackInfo;

/// Read tags and properties. Never fails: falls back to `TrackInfo::from_path`.
pub fn read_track(path: &Path) -> TrackInfo {
    read_tags(path, ParseOptions::new())
}

/// Playback and session restore need tags, not embedded picture data.
pub(crate) fn queue_track(path: &Path) -> TrackInfo {
    read_tags(path, ParseOptions::new().read_cover_art(false))
}

fn read_tags(path: &Path, options: ParseOptions) -> TrackInfo {
    let mut info = TrackInfo::from_path(path);
    // lofty is hardened against bad input, but a panic here must never reach the UI.
    let Ok(Some((file, mp4_codec))) = std::panic::catch_unwind(|| open(path, options)) else {
        tracing::debug!("metadata: fallback for {}", path.display());
        return info;
    };

    let codec = codec_name(file.file_type(), mp4_codec);
    let lossless = matches!(
        codec.as_str(),
        "FLAC" | "WAV" | "AIFF" | "ALAC" | "WavPack" | "APE"
    );

    let p = file.properties();
    info.duration = Some(p.duration()).filter(|d| !d.is_zero());
    info.sample_rate = p.sample_rate().filter(|&r| r > 0);
    info.channels = p.channels().filter(|&c| c > 0).map(u16::from);
    info.bit_depth = p.bit_depth().filter(|&b| lossless && b > 0).map(u32::from);
    info.bitrate_kbps = p.audio_bitrate().or(p.overall_bitrate()).filter(|&b| b > 0);
    info.codec = Some(codec);

    // Primary tag first, then any other tag the file carries.
    let mut tags: Vec<&Tag> = file.primary_tag().into_iter().collect();
    tags.extend(
        file.tags()
            .iter()
            .filter(|t| t.tag_type() != file.primary_tag_type()),
    );
    let text = |f: &dyn Fn(&Tag) -> Option<String>| {
        tags.iter()
            .find_map(|t| f(t).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()))
    };

    if let Some(title) = text(&|t| t.title().map(|s| s.into_owned())) {
        info.title = title;
        info.title_from_file = false;
    }
    info.artist = text(&|t| t.artist().map(|s| s.into_owned()));
    info.album = text(&|t| t.album().map(|s| s.into_owned()));
    info.album_artist = text(&|t| t.get_string(ItemKey::AlbumArtist).map(str::to_owned));
    info.genre = text(&|t| t.genre().map(|s| s.into_owned()));
    info.track_no = tags.iter().find_map(|t| t.track()).filter(|&n| n > 0);
    info.disc_no = tags.iter().find_map(|t| t.disk()).filter(|&n| n > 0);
    info.year = tags.iter().find_map(|t| tag_year(t));
    info.has_cover = tags.iter().any(|t| !t.pictures().is_empty());
    info
}

/// Embedded front cover (or first picture) bytes, if any.
pub fn read_cover(path: &Path) -> Option<Vec<u8>> {
    let (file, _) =
        std::panic::catch_unwind(|| open(path, ParseOptions::new().read_properties(false)))
            .ok()??;
    let pics = || file.tags().iter().flat_map(|t| t.pictures());
    pics()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| pics().next())
        .map(|p| p.data().to_vec())
        .filter(|d| !d.is_empty())
}

/// Parse tags (+ properties) without decoding. MP4 is read concretely to learn AAC vs ALAC.
fn open(path: &Path, opts: ParseOptions) -> Option<(TaggedFile, Option<Mp4Codec>)> {
    let probe = Probe::open(path)
        .ok()?
        .options(opts)
        .guess_file_type()
        .ok()?;
    if probe.file_type() == Some(FileType::Mp4) {
        let mut reader = BufReader::new(File::open(path).ok()?);
        let mp4 = Mp4File::read_from(&mut reader, opts).ok()?;
        let codec = mp4.properties().codec();
        return Some((mp4.into(), codec));
    }
    Some((probe.read().ok()?, None))
}

fn codec_name(ft: FileType, mp4: Option<Mp4Codec>) -> String {
    let s = match ft {
        FileType::Aac => "AAC",
        FileType::Aiff => "AIFF",
        FileType::Ape => "APE",
        FileType::Dff => "DFF",
        FileType::Dsf => "DSF",
        FileType::Flac => "FLAC",
        FileType::Mpeg => "MP3",
        FileType::Mp4 => match mp4 {
            Some(Mp4Codec::ALAC) => "ALAC",
            Some(Mp4Codec::FLAC) => "FLAC",
            Some(Mp4Codec::MP3) => "MP3",
            // ponytail: unknown MP4 audio reported as AAC (the common case); add codecs as lofty does.
            _ => "AAC",
        },
        FileType::Mpc => "Musepack",
        FileType::Opus => "Opus",
        FileType::Vorbis => "Vorbis",
        FileType::Speex => "Speex",
        FileType::Wav => "WAV",
        FileType::WavPack => "WavPack",
        other => return format!("{other:?}"),
    };
    s.to_owned()
}

fn tag_year(t: &Tag) -> Option<i32> {
    if let Some(ts) = t.date().filter(|d| d.year > 0) {
        return Some(i32::from(ts.year));
    }
    // Free-form dates Timestamp rejects (e.g. "2026/01"): take a leading 4-digit year.
    [ItemKey::Year, ItemKey::RecordingDate, ItemKey::ReleaseDate]
        .into_iter()
        .filter_map(|k| t.get_string(k))
        .find_map(|s| {
            let y = s.trim().get(..4)?;
            if y.bytes().all(|b| b.is_ascii_digit()) {
                y.parse().ok()
            } else {
                None
            }
        })
        .filter(|&y| y > 0)
}
