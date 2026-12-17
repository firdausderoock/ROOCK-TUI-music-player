//! Native output via cpal (audio-owned).
//!
//! The data callback is real-time safe: no blocking locks (only `try_lock`, contended solely while
//! an old and a rebuilt stream overlap), no allocation, no IO. It pops interleaved stereo f32
//! (already at the device rate) from the SPSC ring fed by the decoder worker.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use anyhow::{Context, anyhow, bail};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

use super::buffer::TapWriter;

/// Frames processed per inner block of the callback (bounds the preallocated scratch).
const BLOCK_FRAMES: usize = 1024;

/// Lock-free control/status shared by engine, decoder worker and callback.
#[derive(Debug, Default)]
pub struct OutputShared {
    /// f32 bits, 0..=1.
    pub volume: AtomicU32,
    pub muted: AtomicBool,
    /// When set the callback outputs silence and consumes nothing.
    pub paused: AtomicBool,
    /// Flush protocol: requester bumps `flush_req`; the callback discards the ring, adopts
    /// `flush_generation`, zeroes `played_frames`, then stores `flush_ack = flush_req`.
    pub flush_req: AtomicU64,
    pub flush_ack: AtomicU64,
    pub flush_generation: AtomicU64,
    /// Real frames written to the device since the last flush (underrun silence not counted).
    pub played_frames: AtomicU64,
    /// Decoder pushed its final sample for the current flush epoch.
    pub decoder_eof: AtomicBool,
    /// Callback observed `decoder_eof` with an empty ring.
    pub drained: AtomicBool,
    pub device_rate: AtomicU32,
    /// Track position (ms) that `played_frames == 0` corresponds to; set before each flush.
    pub base_ms: AtomicU64,
}

impl OutputShared {
    pub fn new() -> Self {
        let s = Self::default();
        s.volume.store(1.0f32.to_bits(), Ordering::Relaxed);
        s.paused.store(true, Ordering::Relaxed);
        s
    }
    pub fn flushed(&self) -> bool {
        self.flush_ack.load(Ordering::Acquire) == self.flush_req.load(Ordering::Acquire)
    }
}

/// State owned by whichever stream callback is current. Survives stream rebuilds.
pub struct CallbackState {
    pub consumer: rtrb::Consumer<f32>,
    pub tap: TapWriter,
    generation: u64,
    scratch: Vec<f32>,
}

impl CallbackState {
    pub fn new(consumer: rtrb::Consumer<f32>, tap: TapWriter) -> Self {
        Self {
            consumer,
            tap,
            generation: 0,
            scratch: vec![0.0; BLOCK_FRAMES * 2],
        }
    }
}

pub struct Output {
    _stream: cpal::Stream,
    pub device_rate: u32,
    pub channels: u16,
    pub device_name: String,
}

/// Names of all output devices on the default host (for `--list-devices`).
pub fn list_devices() -> Vec<String> {
    let host = cpal::default_host();
    host.output_devices()
        .map(|it| it.map(|d| d.to_string()).collect())
        .unwrap_or_default()
}

/// Output device whose name contains `preferred` (case-insensitive), else the default.
fn pick_device(host: &cpal::Host, preferred: Option<&str>) -> anyhow::Result<cpal::Device> {
    if let Some(want) = preferred.map(str::to_lowercase) {
        let found = host
            .output_devices()
            .ok()
            .and_then(|mut it| it.find(|d| d.to_string().to_lowercase().contains(&want)));
        match found {
            Some(d) => return Ok(d),
            None => tracing::warn!("output device '{want}' not found, using default"),
        }
    }
    host.default_output_device()
        .ok_or_else(|| anyhow!("no default output device"))
}

/// Build and start a stream on the preferred (or default) output device with its default config.
pub fn open(
    shared: &Arc<OutputShared>,
    state: &Arc<Mutex<CallbackState>>,
    tap_shared: &Arc<super::buffer::TapShared>,
    errors: Sender<cpal::Error>,
    preferred: Option<&str>,
) -> anyhow::Result<Output> {
    let host = cpal::default_host();
    let device = pick_device(&host, preferred)?;
    let device_name = device.to_string();
    let supported = device
        .default_output_config()
        .context("query default output config")?;
    let config = supported.config();
    let (rate, channels) = (config.sample_rate, config.channels);
    if channels == 0 || rate == 0 {
        bail!("invalid device config {config:?}");
    }
    shared.device_rate.store(rate, Ordering::Release);
    tap_shared.sample_rate.store(rate, Ordering::Release);

    macro_rules! build {
        ($t:ty) => {
            build_stream::<$t>(&device, config, shared.clone(), state.clone(), errors)
        };
    }
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build!(f32),
        SampleFormat::F64 => build!(f64),
        SampleFormat::I16 => build!(i16),
        SampleFormat::I32 => build!(i32),
        SampleFormat::I8 => build!(i8),
        SampleFormat::U16 => build!(u16),
        SampleFormat::U32 => build!(u32),
        SampleFormat::U8 => build!(u8),
        f => bail!("unsupported device sample format {f}"),
    }?;
    stream.play().context("start output stream")?;
    tracing::info!("output: {device_name} {rate} Hz {channels} ch");
    Ok(Output {
        _stream: stream,
        device_rate: rate,
        channels,
        device_name,
    })
}

fn build_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    shared: Arc<OutputShared>,
    state: Arc<Mutex<CallbackState>>,
    errors: Sender<cpal::Error>,
) -> anyhow::Result<cpal::Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    let stream = device.build_output_stream(
        config,
        move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
            render(data, channels, &shared, &state);
        },
        move |e| {
            let _ = errors.send(e);
        },
        None,
    )?;
    Ok(stream)
}

fn render<T: SizedSample + FromSample<f32>>(
    data: &mut [T],
    channels: usize,
    shared: &OutputShared,
    state: &Mutex<CallbackState>,
) {
    let silence = T::from_sample(0.0f32);
    let Ok(mut guard) = state.try_lock() else {
        data.fill(silence);
        return;
    };
    let st = &mut *guard;

    let req = shared.flush_req.load(Ordering::Acquire);
    if req != shared.flush_ack.load(Ordering::Acquire) {
        let n = st.consumer.slots();
        if let Ok(chunk) = st.consumer.read_chunk(n) {
            chunk.commit_all();
        }
        st.generation = shared.flush_generation.load(Ordering::Acquire);
        shared.played_frames.store(0, Ordering::Release);
        shared.flush_ack.store(req, Ordering::Release);
    }

    if shared.paused.load(Ordering::Acquire) {
        data.fill(silence);
        return;
    }

    let gain = if shared.muted.load(Ordering::Relaxed) {
        0.0
    } else {
        f32::from_bits(shared.volume.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    };
    let mut played = 0u64;
    for out in data.chunks_mut(BLOCK_FRAMES * channels) {
        let frames = out.len() / channels;
        let avail = st.consumer.slots() / 2;
        let take = frames.min(avail);
        let buf = &mut st.scratch[..take * 2];
        let (popped, _) = st.consumer.pop_partial_slice(buf);
        let take = popped.len() / 2;
        if take > 0 {
            // Tap gets PRE-volume PCM so visualizers are independent of volume/mute.
            let samples = &st.scratch[..take * 2];
            st.tap.write(samples, st.generation);
            played += take as u64;
        }
        for (i, frame) in out.chunks_mut(channels).enumerate() {
            if i >= take {
                frame.fill(silence);
                continue;
            }
            let l = (st.scratch[2 * i] * gain).clamp(-1.0, 1.0);
            let r = (st.scratch[2 * i + 1] * gain).clamp(-1.0, 1.0);
            if channels == 1 {
                frame[0] = T::from_sample((l + r) * 0.5);
            } else {
                frame[0] = T::from_sample(l);
                frame[1] = T::from_sample(r);
                for s in &mut frame[2..] {
                    *s = silence;
                }
            }
        }
    }
    if played > 0 {
        shared.played_frames.fetch_add(played, Ordering::AcqRel);
    }
    if shared.decoder_eof.load(Ordering::Acquire) && st.consumer.is_empty() {
        shared.drained.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::buffer::pcm_tap;

    #[test]
    fn render_volume_flush_pause_and_counting() {
        let shared = OutputShared::new();
        let (mut prod, cons) = rtrb::RingBuffer::new(64);
        let (tap, mut tap_r) = pcm_tap(64);
        let state = Mutex::new(CallbackState::new(cons, tap));
        let mut out = [0i16; 12]; // 3 channels x 4 frames

        let _ = prod.push_partial_slice(&[1.0, -1.0, 0.5, 0.5]);
        render(&mut out, 3, &shared, &state); // paused: silence, nothing consumed
        assert!(out.iter().all(|&s| s == 0));
        assert_eq!(shared.played_frames.load(Ordering::Relaxed), 0);

        shared.paused.store(false, Ordering::Relaxed);
        shared.volume.store(0.5f32.to_bits(), Ordering::Relaxed);
        render(&mut out, 3, &shared, &state);
        assert_eq!(shared.played_frames.load(Ordering::Relaxed), 2); // underrun not counted
        assert!(out[0] > 16_000 && out[0] < 16_500 && out[1] < -16_000 && out[2] == 0);
        assert!(out[6..].iter().all(|&s| s == 0));
        let mut tapped = Vec::new();
        tap_r.read_into(&mut tapped);
        assert_eq!(tapped, [1.0, -1.0, 0.5, 0.5]); // pre-volume

        let _ = prod.push_partial_slice(&[0.9; 8]);
        shared.flush_generation.store(7, Ordering::Relaxed);
        shared.flush_req.store(1, Ordering::Relaxed);
        render(&mut out, 3, &shared, &state);
        assert!(shared.flushed());
        assert!(out.iter().all(|&s| s == 0)); // stale data discarded
        assert_eq!(shared.played_frames.load(Ordering::Relaxed), 0);

        shared.decoder_eof.store(true, Ordering::Relaxed);
        let mut mono = [0f32; 2];
        let _ = prod.push_partial_slice(&[0.2, 0.4]);
        render(&mut mono, 1, &shared, &state);
        assert!((mono[0] - 0.15).abs() < 1e-6 && mono[1] == 0.0);
        assert!(shared.drained.load(Ordering::Relaxed));
        assert_eq!(tap_r.generation(), 7);
    }
}
