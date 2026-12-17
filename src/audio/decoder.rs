//! Symphonia decoding: probe, decode to interleaved stereo f32, seek (audio-owned).

use std::fs::File;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use symphonia::core::codecs::audio::well_known::*;
use symphonia::core::codecs::audio::{AudioCodecId, AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::{Error as SymError, SeekErrorKind};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase, Timestamp};

use crate::types::StreamInfo;

/// Max packets to try before giving up on finding decodable audio in `open`.
const MAX_PROBE_PACKETS: usize = 64;

fn codecs() -> &'static CodecRegistry {
    static REG: OnceLock<CodecRegistry> = OnceLock::new();
    REG.get_or_init(|| {
        let mut r = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut r);
        r.register_audio_decoder::<symphonia_opus::OpusDecoder>();
        r
    })
}

fn is_pcm(id: AudioCodecId) -> bool {
    (CODEC_ID_PCM_S32LE..=CODEC_ID_PCM_F64BE_PLANAR).contains(&id)
}

fn codec_name(id: AudioCodecId) -> String {
    match id {
        CODEC_ID_MP3 => "MP3".into(),
        CODEC_ID_MP2 => "MP2".into(),
        CODEC_ID_MP1 => "MP1".into(),
        CODEC_ID_FLAC => "FLAC".into(),
        CODEC_ID_AAC => "AAC".into(),
        CODEC_ID_ALAC => "ALAC".into(),
        CODEC_ID_VORBIS => "Vorbis".into(),
        CODEC_ID_OPUS => "Opus".into(),
        id if is_pcm(id) => "PCM".into(),
        other => format!("{other:?}"),
    }
}

fn time_to_duration(t: Time) -> Duration {
    Duration::from_secs_f64(t.as_secs_f64().max(0.0))
}

pub struct Decoder {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    info: StreamInfo,
    /// Decoded-but-not-returned stereo samples (from `open`'s validation decode).
    pending: Vec<f32>,
    /// After a seek: drop decoded frames before this timestamp.
    skip_until: Option<Timestamp>,
    scratch: Vec<f32>,
    eof: bool,
}

impl Decoder {
    pub fn open(path: &Path) -> anyhow::Result<Decoder> {
        let file = File::open(path).with_context(|| format!("open {}", path.display()))?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let format = symphonia::default::get_probe()
            .probe(
                &hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|e| anyhow!("unsupported or corrupt file: {e}"))?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| anyhow!("no audio track"))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| anyhow!("no audio codec parameters (DRM or unsupported codec)"))?
            .clone();
        let decoder = codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(|e| anyhow!("unsupported codec {}: {e}", codec_name(params.codec)))?;
        let rate_hint = params.sample_rate.unwrap_or(0);
        let duration = match (track.time_base, track.duration) {
            (Some(tb), Some(d)) => tb.calc_duration(d).map(time_to_duration),
            _ => None,
        }
        .or_else(|| {
            let n = track.num_frames?;
            (rate_hint > 0).then(|| Duration::from_secs_f64(n as f64 / rate_hint as f64))
        });
        let lossless =
            matches!(params.codec, CODEC_ID_FLAC | CODEC_ID_ALAC) || is_pcm(params.codec);
        let bit_depth = decoder
            .codec_params()
            .bits_per_sample
            .or(params.bits_per_sample)
            .filter(|_| lossless);
        let mut d = Decoder {
            track_id: track.id,
            time_base: track.time_base,
            format,
            decoder,
            info: StreamInfo {
                codec: codec_name(params.codec),
                sample_rate: rate_hint,
                channels: params.channels.as_ref().map_or(0, |c| c.count() as u16),
                bit_depth,
                duration,
            },
            pending: Vec::new(),
            skip_until: None,
            scratch: Vec::new(),
            eof: false,
        };
        // Decode up to the first real audio so corrupt files fail here and the reported
        // rate/channels are what the decoder actually produces (e.g. Opus decodes at 48 kHz).
        let mut first = Vec::new();
        for _ in 0..MAX_PROBE_PACKETS {
            if !d.decode_packet(&mut first)? || !first.is_empty() {
                break;
            }
        }
        if first.is_empty() || d.info.sample_rate == 0 {
            bail!("no decodable audio in {}", path.display());
        }
        d.pending = first;
        Ok(d)
    }

    pub fn info(&self) -> &StreamInfo {
        &self.info
    }

    /// Append interleaved stereo f32 at the source rate. Returns false at EOF.
    pub fn next_chunk(&mut self, out: &mut Vec<f32>) -> anyhow::Result<bool> {
        if !self.pending.is_empty() {
            out.append(&mut self.pending);
            return Ok(true);
        }
        if self.eof {
            return Ok(false);
        }
        self.decode_packet(out)
    }

    /// Read and decode one packet of our track. Ok(false) at EOF.
    fn decode_packet(&mut self, out: &mut Vec<f32>) -> anyhow::Result<bool> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                // ponytail: chained Ogg (ResetRequired) ends the track; rebuild the decoder
                // here if chained streams ever matter.
                Ok(None) | Err(SymError::ResetRequired) => {
                    self.eof = true;
                    return Ok(false);
                }
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    self.eof = true;
                    return Ok(false);
                }
                Err(e) => return Err(anyhow!("read error: {e}")),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let buf = match self.decoder.decode(&packet) {
                Ok(b) => b,
                Err(SymError::DecodeError(e)) => {
                    tracing::debug!("decode error, skipping packet: {e}");
                    continue;
                }
                Err(SymError::IoError(e)) => {
                    tracing::debug!("decode io error, skipping packet: {e}");
                    continue;
                }
                Err(e) => return Err(anyhow!("decode failed: {e}")),
            };
            let ch = buf.spec().channels().count();
            let rate = buf.spec().rate();
            let frames = buf.frames();
            if ch == 0 || frames == 0 {
                continue;
            }
            self.info.sample_rate = rate;
            self.info.channels = ch as u16;
            buf.copy_to_vec_interleaved(&mut self.scratch);

            let mut skip = 0;
            if let (Some(target), Some(tb)) = (self.skip_until, self.time_base) {
                let secs = (target.get() - packet.pts.get()) as f64 * f64::from(tb);
                skip = (secs * rate as f64).round().max(0.0) as usize;
                if skip >= frames {
                    continue;
                }
            }
            self.skip_until = None;
            // ponytail: >2 channels keep the first two (FL/FR); an ITU downmix is the upgrade.
            for frame in self.scratch.chunks_exact(ch).skip(skip) {
                let l = frame[0];
                out.push(l);
                out.push(if ch == 1 { l } else { frame[1] });
            }
            return Ok(true);
        }
    }

    /// Seek to `t` (clamped to duration), reset the codec. Returns the actual position.
    pub fn seek(&mut self, t: Duration) -> anyhow::Result<Duration> {
        let t = self.info.duration.map_or(t, |d| t.min(d));
        self.pending.clear();
        self.skip_until = None;
        let time =
            Time::try_from_secs_f64(t.as_secs_f64()).ok_or_else(|| anyhow!("bad seek time"))?;
        let res = self.format.seek(
            SeekMode::Accurate,
            SeekTo::Time {
                time,
                track_id: Some(self.track_id),
            },
        );
        self.decoder.reset();
        match res {
            Ok(seeked) => {
                self.eof = false;
                self.skip_until = Some(seeked.required_ts);
                Ok(self
                    .time_base
                    .and_then(|tb| tb.calc_time(seeked.required_ts))
                    .map_or(t, time_to_duration))
            }
            Err(SymError::SeekError(SeekErrorKind::OutOfRange)) => {
                self.eof = true;
                Ok(self.info.duration.unwrap_or(t))
            }
            Err(e) => Err(anyhow!("seek failed: {e}")),
        }
    }
}

/// Stateful linear resampler for interleaved stereo f32.
// ponytail: linear interpolation is the quality ceiling (aliasing/HF roll-off when rates differ);
// a windowed-sinc resampler (e.g. rubato) is the upgrade path.
pub struct Resampler {
    /// Input frames advanced per output frame (src / dst).
    step: f64,
    /// Read position; 0.0 = `prev`, 1.0 = first frame of the next input chunk.
    pos: f64,
    prev: [f32; 2],
    passthrough: bool,
}

impl Resampler {
    pub fn new(src_rate: u32, dst_rate: u32) -> Self {
        Self {
            step: src_rate as f64 / dst_rate.max(1) as f64,
            pos: 1.0,
            prev: [0.0; 2],
            passthrough: src_rate == dst_rate,
        }
    }

    /// Forget history (after seek/flush).
    pub fn reset(&mut self) {
        self.pos = 1.0;
        self.prev = [0.0; 2];
    }

    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.passthrough {
            out.extend_from_slice(input);
            return;
        }
        let n = input.len() / 2;
        if n == 0 {
            return;
        }
        // Virtual frames: v(0) = prev, v(k) = input frame k-1.
        let prev = self.prev;
        let v = |k: usize| -> [f32; 2] {
            if k == 0 {
                prev
            } else {
                [input[2 * k - 2], input[2 * k - 1]]
            }
        };
        let mut pos = self.pos;
        out.reserve(((n as f64 / self.step) as usize + 2) * 2);
        while (pos as usize) < n {
            let i = pos as usize;
            let f = (pos - i as f64) as f32;
            let (a, b) = (v(i), v(i + 1));
            out.push(a[0] + (b[0] - a[0]) * f);
            out.push(a[1] + (b[1] - a[1]) * f);
            pos += self.step;
        }
        self.prev = v(n);
        self.pos = pos - n as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_ratio_and_continuity() {
        let mut r = Resampler::new(44_100, 48_000);
        let input: Vec<f32> = (0..44_100).flat_map(|i| [i as f32, -(i as f32)]).collect();
        let mut out = Vec::new();
        for c in input.chunks(1000) {
            r.process(c, &mut out);
        }
        let frames = out.len() / 2;
        assert!((frames as i64 - 48_000).abs() <= 2, "{frames}");
        // Ramp stays monotonic across chunk boundaries.
        assert!(
            out.chunks(2)
                .zip(out.chunks(2).skip(1))
                .all(|(a, b)| b[0] >= a[0])
        );
    }
}
