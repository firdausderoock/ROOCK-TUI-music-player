//! Engine smoke test on the real default output device (skips when none). Plays ~2.5 s of a
//! quiet sine (volume 0.05).

use std::path::Path;
use std::sync::mpsc::Receiver;
use std::thread::sleep;
use std::time::{Duration, Instant};

use cpal::traits::HostTrait;
use roock::audio::buffer::pcm_tap;
use roock::types::{AudioCommand, AudioEvent};

fn wait_for(
    rx: &Receiver<AudioEvent>,
    timeout: Duration,
    pred: impl Fn(&AudioEvent) -> bool,
) -> Option<AudioEvent> {
    let end = Instant::now() + timeout;
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(ev) if pred(&ev) => return Some(ev),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
    None
}

#[test]
fn engine_transport_on_default_device() {
    if cpal::default_host().default_output_device().is_none() {
        println!("skip: no default output device");
        return;
    }
    let (tap, mut tap_r) = pcm_tap(48_000);
    let h = match roock::audio::start(tap, None) {
        Ok(h) => h,
        Err(e) => {
            println!("skip: audio start failed: {e:#}");
            return;
        }
    };
    let wav = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sine.wav");
    h.send(AudioCommand::SetVolume(0.05));

    // Bad file: Error + Stopped, never panics.
    h.send(AudioCommand::Load {
        path: Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corrupt.mp3"),
        start_paused: false,
    });
    assert!(
        wait_for(&h.events, Duration::from_secs(2), |e| matches!(
            e,
            AudioEvent::Error { .. }
        ))
        .is_some()
    );

    h.send(AudioCommand::Load {
        path: wav.clone(),
        start_paused: false,
    });
    let started = wait_for(&h.events, Duration::from_secs(2), |e| {
        matches!(e, AudioEvent::Started { .. })
    })
    .expect("Started");
    let AudioEvent::Started {
        generation, stream, ..
    } = started
    else {
        unreachable!()
    };
    assert_eq!(stream.codec, "PCM");
    assert_eq!(
        h.status
            .generation
            .load(std::sync::atomic::Ordering::Relaxed),
        generation
    );

    sleep(Duration::from_millis(600));
    let p1 = h.status.position();
    println!("position after 600 ms: {p1:?}");
    assert!(
        p1 >= Duration::from_millis(250) && p1 <= Duration::from_millis(800),
        "{p1:?}"
    );
    let mut tapped = Vec::new();
    tap_r.read_into(&mut tapped);
    assert!(!tapped.is_empty(), "tap received PCM");
    assert!(
        tapped.iter().any(|s| s.abs() > 0.1),
        "tap is pre-volume (volume 0.05)"
    );

    h.send(AudioCommand::Pause);
    sleep(Duration::from_millis(150));
    let paused_at = h.status.position();
    sleep(Duration::from_millis(300));
    assert_eq!(h.status.position(), paused_at, "pause freezes position");

    h.send(AudioCommand::Seek(Duration::from_millis(1500)));
    sleep(Duration::from_millis(150));
    let p2 = h.status.position();
    println!("after seek while paused: {p2:?}");
    assert!(p2.abs_diff(Duration::from_millis(1500)) < Duration::from_millis(30));

    h.send(AudioCommand::SeekBy(-0.5));
    sleep(Duration::from_millis(100));
    assert!(h.status.position().abs_diff(Duration::from_millis(1000)) < Duration::from_millis(30));

    h.send(AudioCommand::Play);
    let fin = wait_for(&h.events, Duration::from_secs(3), |e| {
        matches!(e, AudioEvent::Finished { .. })
    })
    .expect("Finished");
    assert_eq!(fin, AudioEvent::Finished { generation });
    let end = h.status.position();
    println!("position at finish: {end:?}");
    assert!(end >= Duration::from_millis(1900), "{end:?}");

    h.send(AudioCommand::Stop);
    sleep(Duration::from_millis(100));
    assert_eq!(h.status.position(), Duration::ZERO);
    h.send(AudioCommand::Shutdown);
    let t = Instant::now();
    while h.events.recv_timeout(Duration::from_secs(2)).is_ok() {}
    assert!(t.elapsed() < Duration::from_secs(2), "engine shut down");
}
