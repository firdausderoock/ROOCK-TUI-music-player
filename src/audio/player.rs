//! Engine thread: transport state machine (audio-owned).
//!
//! Threads: `roock-audio-engine` (commands, events, position, device recovery) and
//! `roock-audio-decode` (one long-lived worker: decode, resample, push into the SPSC ring).
//! The cpal callback (output.rs) pops the ring. Seek/Load/Stop use the flush protocol in
//! `OutputShared`, so stale samples never play.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::buffer::{TapShared, TapWriter};
use super::decoder::{Decoder, Resampler};
use super::output::{self, CallbackState, Output, OutputShared};
use super::{AudioHandle, SharedStatus};
use crate::types::{AudioCommand, AudioEvent, PlayState, StreamInfo};

/// Ring capacity in samples (interleaved stereo): 0.75 s at 48 kHz. Must be even.
const RING_SAMPLES: usize = 72_000;
const TICK: Duration = Duration::from_millis(20);
const RING_FULL_WAIT: Duration = Duration::from_millis(10);
const FLUSH_TIMEOUT: Duration = Duration::from_millis(300);
const REBUILD_RETRY: Duration = Duration::from_secs(1);

pub fn start(tap: TapWriter, device: Option<String>) -> anyhow::Result<AudioHandle> {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    let status = Arc::new(SharedStatus::default());
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let st = status.clone();
    thread::Builder::new()
        .name("roock-audio-engine".into())
        .spawn(move || engine_main(tap, cmd_rx, ev_tx, st, ready_tx, device))?;
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(AudioHandle {
            commands: cmd_tx,
            events: ev_rx,
            status,
        }),
        Ok(Err(e)) => Err(anyhow::anyhow!(e)),
        Err(_) => anyhow::bail!("audio engine thread died during startup"),
    }
}

enum Work {
    Load {
        decoder: Box<Decoder>,
        generation: u64,
        path: PathBuf,
        op: u64,
    },
    Seek {
        to: Duration,
        op: u64,
    },
    Stop {
        op: u64,
    },
}

struct Engine {
    events: Sender<AudioEvent>,
    status: Arc<SharedStatus>,
    shared: Arc<OutputShared>,
    work: Option<Sender<Work>>,
    state: PlayState,
    generation: u64,
    /// Last loaded track (Play after Stop/Finished restarts it).
    path: Option<PathBuf>,
    stream: Option<StreamInfo>,
    /// Worker ops issued; `ops_done` in `WorkerShared` catches up when applied + flushed.
    ops_issued: u64,
    ops_done: Arc<AtomicU64>,
    /// Position to report while a worker op is in flight.
    pending_pos: Duration,
}

impl Engine {
    fn emit(&self, ev: AudioEvent) {
        let _ = self.events.send(ev);
    }

    fn set_state(&mut self, s: PlayState) {
        self.shared
            .paused
            .store(s != PlayState::Playing, Ordering::Release);
        if self.state != s {
            self.state = s;
            self.emit(AudioEvent::State(s));
        }
    }

    fn send_work(&mut self, w: impl FnOnce(u64) -> Work, pos: Duration) {
        self.ops_issued += 1;
        self.pending_pos = pos;
        if let Some(tx) = &self.work {
            let _ = tx.send(w(self.ops_issued));
        }
    }

    fn position(&self) -> Duration {
        if self.ops_done.load(Ordering::Acquire) != self.ops_issued || !self.shared.flushed() {
            return self.pending_pos;
        }
        let rate = self.shared.device_rate.load(Ordering::Relaxed).max(1) as u64;
        let played = self.shared.played_frames.load(Ordering::Acquire);
        let ms = self.shared.base_ms.load(Ordering::Acquire) + played * 1000 / rate;
        let pos = Duration::from_millis(ms);
        match self.stream.as_ref().and_then(|s| s.duration) {
            Some(d) => pos.min(d),
            None => pos,
        }
    }

    fn load(&mut self, path: PathBuf, start_paused: bool) {
        self.generation += 1;
        self.status
            .generation
            .store(self.generation, Ordering::Release);
        self.path = Some(path.clone());
        match Decoder::open(&path) {
            Ok(decoder) => {
                let stream = decoder.info().clone();
                let generation = self.generation;
                let p = path.clone();
                self.send_work(
                    |op| Work::Load {
                        decoder: Box::new(decoder),
                        generation,
                        path: p,
                        op,
                    },
                    Duration::ZERO,
                );
                self.stream = Some(stream.clone());
                self.emit(AudioEvent::Started {
                    generation,
                    path,
                    stream,
                });
                self.set_state(if start_paused {
                    PlayState::Paused
                } else {
                    PlayState::Playing
                });
            }
            Err(e) => {
                tracing::warn!("open {}: {e:#}", path.display());
                self.stream = None;
                self.send_work(|op| Work::Stop { op }, Duration::ZERO);
                self.emit(AudioEvent::Error {
                    path: Some(path),
                    message: format!("{e:#}"),
                });
                self.set_state(PlayState::Stopped);
            }
        }
    }

    fn play(&mut self) {
        match self.state {
            PlayState::Paused => self.set_state(PlayState::Playing),
            PlayState::Stopped => {
                if let Some(p) = self.path.clone() {
                    self.load(p, false);
                }
            }
            PlayState::Playing => {}
        }
    }

    fn seek(&mut self, to: Duration) {
        if self.state == PlayState::Stopped || self.stream.is_none() {
            return;
        }
        let to = match self.stream.as_ref().and_then(|s| s.duration) {
            Some(d) => to.min(d),
            None => to,
        };
        self.send_work(|op| Work::Seek { to, op }, to);
    }

    /// Returns false on Shutdown.
    fn handle(&mut self, cmd: AudioCommand) -> bool {
        match cmd {
            AudioCommand::Load { path, start_paused } => self.load(path, start_paused),
            AudioCommand::Play => self.play(),
            AudioCommand::Pause => {
                if self.state == PlayState::Playing {
                    self.set_state(PlayState::Paused);
                }
            }
            AudioCommand::TogglePause => match self.state {
                PlayState::Playing => self.set_state(PlayState::Paused),
                _ => self.play(),
            },
            AudioCommand::Stop => {
                self.send_work(|op| Work::Stop { op }, Duration::ZERO);
                self.set_state(PlayState::Stopped);
            }
            AudioCommand::Seek(t) => self.seek(t),
            AudioCommand::SeekBy(secs) => {
                let cur = self.position().as_secs_f64();
                let target = (cur + secs).max(0.0);
                if target.is_finite() {
                    self.seek(Duration::from_secs_f64(target));
                }
            }
            AudioCommand::SetVolume(v) => {
                let v = if v.is_finite() {
                    v.clamp(0.0, 1.0)
                } else {
                    1.0
                };
                self.shared.volume.store(v.to_bits(), Ordering::Relaxed);
            }
            AudioCommand::SetMuted(m) => self.shared.muted.store(m, Ordering::Relaxed),
            AudioCommand::Shutdown => return false,
        }
        true
    }

    /// Periodic: publish position, detect end of track.
    fn tick(&mut self) {
        let pos = self.position();
        self.status
            .position_ms
            .store(pos.as_millis() as u64, Ordering::Release);
        if self.state == PlayState::Playing
            && self.ops_done.load(Ordering::Acquire) == self.ops_issued
            && self.shared.flushed()
            && self.shared.drained.load(Ordering::Acquire)
        {
            self.set_state(PlayState::Stopped);
            self.emit(AudioEvent::Finished {
                generation: self.generation,
            });
        }
    }
}

fn engine_main(
    tap: TapWriter,
    commands: Receiver<AudioCommand>,
    events: Sender<AudioEvent>,
    status: Arc<SharedStatus>,
    ready: mpsc::SyncSender<Result<(), String>>,
    device: Option<String>,
) {
    let shared = Arc::new(OutputShared::new());
    let (producer, consumer) = rtrb::RingBuffer::new(RING_SAMPLES);
    let tap_shared: Arc<TapShared> = tap.shared.clone();
    let cb_state = Arc::new(Mutex::new(CallbackState::new(consumer, tap)));
    let (err_tx, err_rx) = mpsc::channel::<cpal::Error>();
    let device = device.as_deref();

    let mut output: Option<Output> =
        match output::open(&shared, &cb_state, &tap_shared, err_tx.clone(), device) {
            Ok(o) => Some(o),
            Err(e) => {
                let _ = ready.send(Err(format!("audio output unavailable: {e:#}")));
                return;
            }
        };

    let ops_done = Arc::new(AtomicU64::new(0));
    let (work_tx, work_rx) = mpsc::channel();
    let worker = {
        let (shared, ops_done, events) = (shared.clone(), ops_done.clone(), events.clone());
        thread::Builder::new()
            .name("roock-audio-decode".into())
            .spawn(move || worker_main(work_rx, producer, shared, ops_done, events))
    };
    let worker = match worker {
        Ok(w) => w,
        Err(e) => {
            let _ = ready.send(Err(format!("spawn decoder thread: {e}")));
            return;
        }
    };
    let _ = ready.send(Ok(()));

    let mut eng = Engine {
        events,
        status,
        shared: shared.clone(),
        work: Some(work_tx),
        state: PlayState::Stopped,
        generation: 0,
        path: None,
        stream: None,
        ops_issued: 0,
        ops_done,
        pending_pos: Duration::ZERO,
    };
    let mut next_rebuild: Option<Instant> = None;

    loop {
        match commands.recv_timeout(TICK) {
            Ok(cmd) => {
                if !eng.handle(cmd) {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }

        while let Ok(e) = err_rx.try_recv() {
            use cpal::ErrorKind as K;
            match e.kind() {
                K::Xrun | K::RealtimeDenied | K::DeviceChanged => {
                    tracing::warn!("audio stream: {e}")
                }
                _ if output.is_some() => {
                    tracing::error!("audio stream error: {e}");
                    eng.emit(AudioEvent::Error {
                        path: None,
                        message: format!("audio device error: {e}; reconnecting"),
                    });
                    output = None;
                    next_rebuild = Some(Instant::now());
                }
                _ => {}
            }
        }
        if output.is_none() && next_rebuild.is_some_and(|t| Instant::now() >= t) {
            match output::open(&shared, &cb_state, &tap_shared, err_tx.clone(), device) {
                Ok(o) => {
                    tracing::info!("audio output rebuilt on {}", o.device_name);
                    output = Some(o);
                    next_rebuild = None;
                }
                Err(e) => {
                    tracing::warn!("audio output rebuild failed: {e:#}");
                    next_rebuild = Some(Instant::now() + REBUILD_RETRY);
                }
            }
        }
        eng.tick();
    }

    eng.work = None; // disconnect: worker exits
    let _ = worker.join();
    drop(output);
}

struct Track {
    decoder: Box<Decoder>,
    generation: u64,
    path: PathBuf,
    resampler: Resampler,
    rates: (u32, u32),
    done: bool,
}

/// Request a flush and wait for the callback's ack, so nothing stale is left in the ring.
fn flush(shared: &OutputShared, generation: u64, base: Duration) {
    shared.decoder_eof.store(false, Ordering::Release);
    shared
        .base_ms
        .store(base.as_millis() as u64, Ordering::Release);
    shared.flush_generation.store(generation, Ordering::Release);
    let req = shared.flush_req.fetch_add(1, Ordering::AcqRel) + 1;
    let deadline = Instant::now() + FLUSH_TIMEOUT;
    // ponytail: short sleep-poll (callback must not syscall to wake us). If no callback runs
    // (device lost) we give up after FLUSH_TIMEOUT; the rebuilt stream then flushes on its first
    // callback, discarding up to one ring of fresh audio.
    while shared.flush_ack.load(Ordering::Acquire) != req && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
    shared.drained.store(false, Ordering::Release);
}

fn worker_main(
    rx: Receiver<Work>,
    mut producer: rtrb::Producer<f32>,
    shared: Arc<OutputShared>,
    ops_done: Arc<AtomicU64>,
    events: Sender<AudioEvent>,
) {
    let mut cur: Option<Track> = None;
    let mut src = Vec::new();
    let mut pending: Vec<f32> = Vec::new();
    let mut off = 0usize;
    let mut stalled = false;
    loop {
        let active = cur.as_ref().is_some_and(|t| !t.done);
        let msg = if !active {
            match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => return,
            }
        } else if stalled {
            match rx.recv_timeout(RING_FULL_WAIT) {
                Ok(m) => Some(m),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.try_recv() {
                Ok(m) => Some(m),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            }
        };
        stalled = false;

        if let Some(msg) = msg {
            pending.clear();
            off = 0;
            match msg {
                Work::Load {
                    decoder,
                    generation,
                    path,
                    op,
                } => {
                    drop(cur.take());
                    flush(&shared, generation, Duration::ZERO);
                    cur = Some(Track {
                        decoder,
                        generation,
                        path,
                        resampler: Resampler::new(1, 1),
                        rates: (0, 0),
                        done: false,
                    });
                    ops_done.store(op, Ordering::Release);
                }
                Work::Seek { to, op } => {
                    if let Some(t) = cur.as_mut() {
                        let pos = match t.decoder.seek(to) {
                            Ok(p) => p,
                            Err(e) => {
                                let _ = events.send(AudioEvent::Error {
                                    path: Some(t.path.clone()),
                                    message: format!("{e:#}"),
                                });
                                to
                            }
                        };
                        t.resampler.reset();
                        t.done = false;
                        flush(&shared, t.generation, pos);
                    }
                    ops_done.store(op, Ordering::Release);
                }
                Work::Stop { op } => {
                    cur = None;
                    let generation = shared.flush_generation.load(Ordering::Relaxed);
                    flush(&shared, generation, Duration::ZERO);
                    ops_done.store(op, Ordering::Release);
                }
            }
            continue;
        }

        let Some(t) = cur.as_mut() else { continue };
        if off < pending.len() {
            let (pushed, _) = producer.push_partial_slice(&pending[off..]);
            off += pushed.len();
            stalled = off < pending.len();
            continue;
        }
        pending.clear();
        off = 0;
        src.clear();
        match t.decoder.next_chunk(&mut src) {
            Ok(true) => {
                let rates = (
                    t.decoder.info().sample_rate,
                    shared.device_rate.load(Ordering::Relaxed),
                );
                if rates != t.rates {
                    t.resampler = Resampler::new(rates.0, rates.1);
                    t.rates = rates;
                }
                t.resampler.process(&src, &mut pending);
            }
            Ok(false) => {
                t.done = true;
                shared.decoder_eof.store(true, Ordering::Release);
            }
            Err(e) => {
                tracing::warn!("decode {}: {e:#}", t.path.display());
                let _ = events.send(AudioEvent::Error {
                    path: Some(t.path.clone()),
                    message: format!("{e:#}"),
                });
                t.done = true;
                shared.decoder_eof.store(true, Ordering::Release);
            }
        }
    }
}
