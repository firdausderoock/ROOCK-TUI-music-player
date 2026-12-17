//! Codec matrix: decode every fixture, check duration, codec name and actual L/R tones.

use std::path::{Path, PathBuf};
use std::time::Duration;

use roock::audio::decoder::{Decoder, Resampler};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn decode_all(d: &mut Decoder) -> Vec<f32> {
    let mut out = Vec::new();
    while d.next_chunk(&mut out).expect("decode") {}
    out
}

/// Zero-crossing frequency estimate of one channel over the middle second.
fn tone_hz(stereo: &[f32], ch: usize, rate: u32) -> f64 {
    let frames = stereo.len() / 2;
    let (a, b) = (frames / 4, frames * 3 / 4);
    let s: Vec<f32> = (a..b).map(|i| stereo[2 * i + ch]).collect();
    let crossings = s
        .windows(2)
        .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
        .count();
    crossings as f64 / 2.0 / ((b - a) as f64 / rate as f64)
}

#[test]
fn codec_matrix() {
    let cases = [
        ("sine.wav", "WAV", "PCM", 44_100),
        ("sine.flac", "FLAC", "FLAC", 44_100),
        ("sine.mp3", "MP3", "MP3", 44_100),
        ("sine.ogg", "Ogg", "Vorbis", 44_100),
        ("sine.opus", "Ogg", "Opus", 48_000),
        ("sine.aac", "ADTS", "AAC", 44_100),
        ("sine.m4a", "MP4", "AAC", 44_100),
        ("sine_alac.m4a", "MP4", "ALAC", 44_100),
        ("sine.aiff", "AIFF", "PCM", 44_100),
        ("sine_cover.mp3", "MP3+ID3 cover", "MP3", 44_100),
        ("untagged file ü.wav", "WAV", "PCM", 44_100),
    ];
    let mut failures = Vec::new();
    for (file, container, codec, rate) in cases {
        let result = (|| -> Result<String, String> {
            let mut d = Decoder::open(&fixture(file)).map_err(|e| e.to_string())?;
            let info = d.info().clone();
            let pcm = decode_all(&mut d);
            let secs = pcm.len() as f64 / 2.0 / info.sample_rate as f64;
            let (l, r) = (
                tone_hz(&pcm, 0, info.sample_rate),
                tone_hz(&pcm, 1, info.sample_rate),
            );
            let detail = format!(
                "codec={} rate={} ch={} bits={:?} dur={:?} decoded={secs:.3}s L={l:.1}Hz R={r:.1}Hz",
                info.codec, info.sample_rate, info.channels, info.bit_depth, info.duration
            );
            let ok = info.codec == codec
                && info.sample_rate == rate
                && (secs - 2.0).abs() <= 0.15
                && (l - 440.0).abs() <= 15.0
                && (r - 1000.0).abs() <= 30.0;
            if ok { Ok(detail) } else { Err(detail) }
        })();
        let status = if result.is_ok() { "OK  " } else { "FAIL" };
        let detail = result.as_ref().unwrap_or_else(|e| e);
        println!("{status} {file:<22} {container:<14} {codec:<7} {detail}");
        if result.is_err() {
            failures.push(file);
        }
    }
    assert!(failures.is_empty(), "failed: {failures:?}");
}

#[test]
fn corrupt_and_unsupported_are_errors() {
    for (file, why) in [
        ("corrupt.mp3", "corrupt"),
        ("sine.wv", "WavPack unsupported"),
    ] {
        let r = Decoder::open(&fixture(file));
        println!(
            "ERR  {file:<22} {why}: {}",
            r.as_ref().err().map(|e| e.to_string()).unwrap_or_default()
        );
        assert!(r.is_err(), "{file} should fail");
    }
    assert!(Decoder::open(&fixture("does-not-exist.mp3")).is_err());
}

#[test]
fn seek_then_remaining_is_about_one_second() {
    for file in [
        "sine.wav",
        "sine.flac",
        "sine.mp3",
        "sine.ogg",
        "sine.opus",
        "sine.m4a",
    ] {
        let mut d = Decoder::open(&fixture(file)).unwrap();
        let pos = d.seek(Duration::from_secs(1)).unwrap();
        let rate = d.info().sample_rate;
        let rest = decode_all(&mut d);
        let secs = rest.len() as f64 / 2.0 / rate as f64;
        println!("seek {file}: pos={pos:?} remaining={secs:.3}s");
        assert!((pos.as_secs_f64() - 1.0).abs() < 0.05, "{file} pos {pos:?}");
        assert!((secs - 1.0).abs() <= 0.15, "{file} remaining {secs}");
        assert!((tone_hz(&rest, 0, rate) - 440.0).abs() <= 15.0);
    }
}

#[test]
fn resampler_44100_to_48000_keeps_tone() {
    let mut d = Decoder::open(&fixture("sine.wav")).unwrap();
    let src = decode_all(&mut d);
    let mut rs = Resampler::new(44_100, 48_000);
    let mut out = Vec::new();
    for c in src.chunks(1024) {
        rs.process(c, &mut out);
    }
    let ratio = out.len() as f64 / src.len() as f64;
    assert!((ratio - 48_000.0 / 44_100.0).abs() < 0.001, "ratio {ratio}");
    assert!((tone_hz(&out, 0, 48_000) - 440.0).abs() <= 5.0);
    assert!((tone_hz(&out, 1, 48_000) - 1000.0).abs() <= 10.0);
}
