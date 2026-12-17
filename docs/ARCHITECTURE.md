# ROOCK architecture (T01)

ROOCK — Rust Offline Orchestrated Console Kit · by deroock · `roock`

## Decisions

| Area | Choice | Why |
|---|---|---|
| Toolchain | Rust stable 1.100.1, edition 2024 | installed via rustup (user-local) |
| TUI | ratatui 0.30 + crossterm 0.29 | brief; `ratatui::init()` panic hook restores terminal |
| Decode | symphonia 0.6.1 `all` | pure Rust: MP3, FLAC, WAV, Vorbis, AAC-LC (ADTS + MP4), ALAC, AIFF |
| Opus | symphonia-opus 0.1.3 (MPL-2.0, pure Rust) | symphonia has Ogg Opus demux but no decoder; young crate, gated by fixture test |
| Output | cpal 0.18 (no rodio) | one coherent path: we own the callback, so PCM tap + played-frame position are exact |
| PCM tap | rtrb SPSC ring, `src/audio/buffer.rs` | wait-free, bounded, no alloc in callback; drop on full |
| FFT | rustfft 6 | |
| Metadata | lofty 0.26 | tags, properties, embedded pictures |
| Artwork | image 0.25 (jpeg, png only) | smallest feature set covering embedded covers |
| Scan | walkdir 3 | loop detection, follow_links |
| DB (M3) | rusqlite 0.44 `bundled` | portable, no system SQLite |
| Config | serde + toml + directories | `ProjectDirs("dev","deroock","roock")` |
| Logging | tracing + tracing-subscriber to file in data dir | never to the active TUI |
| Not used | rodio, rand, crossbeam, tokio | std threads + mpsc suffice; shuffle uses tiny xorshift |

WavPack (`.wv`): no pure-Rust decoder in symphonia 0.6 → unsupported, not advertised. WMA/DSD: not supported.

## Data flow

```
file ─► decoder thread (symphonia → stereo f32 → resample to device rate)
         └─► SPSC ring ─► cpal callback ─► device
                              ├─► TapWriter (rtrb) ─► DSP thread ─► Arc<Mutex<VisualizerSnapshot>>
                              └─► played frames → SharedStatus.position_ms
UI thread: crossterm events + AudioEvent/ScanEvent mpsc polling + draw at config.fps
```

- Generation counter increments on every Load/Seek-flush; stale ring samples and events are discarded.
- Audio owns transport; app owns queue (`audio::queue::Queue` pure data) and drives `AudioCommand::Load` on `Finished`.
- Latency of visualization ≈ one device buffer (tap is written in the same callback that feeds the device).

## Contracts (lead-owned)

`src/types.rs`, `src/audio/buffer.rs`, `src/audio/mod.rs` public API, `src/dsp/mod.rs` public API,
`src/library/scanner.rs` + `metadata.rs` signatures, `src/ui/file_browser.rs` public API,
`src/input/mod.rs::Action`, `src/app.rs::App` fields, `Cargo.toml`/`Cargo.lock`.

## Ownership map

| Role | Files |
|---|---|
| lead | Cargo.*, src/{main,lib,cli,config,app,types}.rs, src/audio/buffer.rs, docs/ |
| audio | src/audio/{decoder,output,player,queue}.rs, tests/codecs.rs |
| dsp | src/dsp/** (except public API) |
| tui | src/ui/**, src/input/keybindings.rs |
| library | src/library/** |
| qa | tests/**, .github/workflows/**, README codec matrix |

Parallel work: one git worktree + branch per role, disjoint files, lead merges.
