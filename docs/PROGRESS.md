# ROOCK progress log

Status values: pending · in_progress · blocked · verified. Evidence = commands actually run.

| Task | Owner | Status | Evidence / notes |
|---|---|---|---|
| T01 | lead | verified | rustup 1.100.1 installed (user-authorized); deps resolved in Cargo.lock; contracts in src/types.rs, src/audio/buffer.rs; docs/ARCHITECTURE.md; fixtures via scripts/gen_fixtures.sh |
| T02 | audio | verified | b688dd7: symphonia+cpal engine; tests/codecs.rs (9 codec/container pairs, L/R tones measured), tests/engine.rs on real CoreAudio device (position 586 ms @ 600 ms, seek, Finished generation) |
| T03 | dsp | verified | 0afeb83: Hann/FFT 4096/64 log bands; sine, stereo, silence, peak-hold, generation-reset tests |
| T04 | tui | verified | 3778989: layout, browser, 6 modes, themes; TestBackend tests 0x0..250x80 |
| T05 | library | verified | dcac592: walkdir scanner; Unicode, chmod-000, symlink-loop, dedup tests |
| T06 | lead | verified | merged; fmt/build/test/clippy/release pass; pty smoke of release binary (scripts/smoke_pty.py): real playback, spectrum peaks at 440 Hz/1 kHz, auto-advance, corrupt file skipped, browser/help/resize, terminal restored. Captures: docs/captures/ |
| T07 | tui | verified | e84822a: cover art half-block/ASCII/Braille/blocks/mono, decompression-bomb limits, visualizer polish; 18 ui tests |
| T08 | dsp | verified | delivered with T03 (stereo bands, waveform, waterfall history, reset) |
| T09 | library | verified | dcac592: lofty metadata + cover; fixture table, missing-tag fallback |
| T10 | lead | verified | merged; async cover loading, `c` cycles art; pty captures docs/captures/m2/ show cover in half-block + ASCII, circular, waterfall |
| T11 | library | verified | da3f3df: SQLite (bundled) schema v1, search, favorites, history, playlists, M3U, session; 10k insert 55 ms / search 1 ms (release, measured) |
| T12 | tui | verified | 1eda540: library panel (8 views), live search, playlists, M3U import/export UI; 11 ui_library tests |
| T13 | lead | verified | DB wired in app.rs (upsert on import, history, favorites, session restore w/o autoplay); pty: library views → album → play, search, restore 12/10000-track sessions. Captures docs/captures/m3/ |
| T14 | qa | verified (macOS) | macOS ARM64 full gate + pty smoke; x86_64 build run under Rosetta 2; universal binary (lipo) runs on both slices; perf measured (README). Linux/Windows deferred to a later release (owner decision 2026-12-18); CI jobs for them are non-blocking |
| T15 | lead | verified (macOS) | scripts/package.sh → dist/ arm64, x86_64, universal tarballs + sha256 (local, not published; ad-hoc signed, not notarized). `--list-devices`, `--device`, `output_device` and `[keys]` config added (keymap unit test; device pick + fallback checked live) |
| T16 | lead | pending | optional features; needs separate approved scope |

## Blockers / gaps
- WavPack/WMA/DSD: no pure-Rust decoder in stack → unsupported (optional formats).
- HE-AAC (SBR/PS) not decoded by symphonia AAC-LC decoder; untested.
- Opus relies on symphonia-opus 0.1.3 (young crate); verified only by fixture tests.
- Linux/Windows: deferred to a later release (owner decision 2026-12-18). CI jobs exist but are non-blocking and have never run (no remote push authorized).
- Intel Mac: verified under Rosetta 2 only, not on physical Intel hardware.
- Distribution: binaries are ad-hoc signed, not notarized (needs an Apple Developer ID); users must clear quarantine.
- License: pending owner decision (no LICENSE file).
