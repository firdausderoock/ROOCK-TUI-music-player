//! Bounded, lock-free PCM tap from the audio callback to the DSP worker (lead-owned contract).
//! Samples are interleaved stereo f32 at the output device rate.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

#[derive(Default)]
pub struct TapShared {
    /// Output device sample rate (Hz). Set by audio before the stream starts.
    pub sample_rate: AtomicU32,
    /// Generation of the samples most recently written by the callback.
    pub generation: AtomicU64,
}

/// Real-time side. `write` never blocks or allocates; excess samples are dropped.
pub struct TapWriter {
    producer: rtrb::Producer<f32>,
    pub shared: Arc<TapShared>,
}

/// DSP side.
pub struct TapReader {
    consumer: rtrb::Consumer<f32>,
    pub shared: Arc<TapShared>,
}

/// `capacity` in samples (interleaved). ~0.5 s of 48 kHz stereo = 48_000.
pub fn pcm_tap(capacity: usize) -> (TapWriter, TapReader) {
    let (producer, consumer) = rtrb::RingBuffer::new(capacity);
    let shared = Arc::new(TapShared::default());
    (
        TapWriter {
            producer,
            shared: shared.clone(),
        },
        TapReader { consumer, shared },
    )
}

impl TapWriter {
    /// Write interleaved stereo samples tagged with `generation`. Returns samples written.
    pub fn write(&mut self, samples: &[f32], generation: u64) -> usize {
        self.shared.generation.store(generation, Ordering::Relaxed);
        let n = samples.len().min(self.producer.slots()) & !1; // keep L/R pairs aligned
        if n == 0 {
            return 0;
        }
        if let Ok(mut chunk) = self.producer.write_chunk_uninit(n) {
            let (a, b) = chunk.as_mut_slices();
            for (dst, src) in a.iter_mut().chain(b.iter_mut()).zip(samples) {
                dst.write(*src);
            }
            // SAFETY: all n slots initialized above.
            unsafe { chunk.commit_all() };
        }
        n
    }
}

impl TapReader {
    /// Append all available samples to `out`. Returns count appended.
    pub fn read_into(&mut self, out: &mut Vec<f32>) -> usize {
        let n = self.consumer.slots() & !1;
        if n == 0 {
            return 0;
        }
        match self.consumer.read_chunk(n) {
            Ok(chunk) => {
                let (a, b) = chunk.as_slices();
                out.extend_from_slice(a);
                out.extend_from_slice(b);
                chunk.commit_all();
                n
            }
            Err(_) => 0,
        }
    }
    pub fn sample_rate(&self) -> u32 {
        self.shared.sample_rate.load(Ordering::Relaxed)
    }
    pub fn generation(&self) -> u64 {
        self.shared.generation.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_and_pair_aligned() {
        let (mut w, mut r) = pcm_tap(8);
        assert_eq!(w.write(&[0.1; 5], 1), 4);
        assert_eq!(w.write(&[0.2; 10], 1), 4);
        assert_eq!(w.write(&[0.3; 2], 1), 0); // full: dropped, never blocks
        let mut out = Vec::new();
        assert_eq!(r.read_into(&mut out), 8);
        assert_eq!(out[..4], [0.1; 4]);
        assert_eq!(r.generation(), 1);
    }
}
