# ROOCK — Master Engineering Brief

**Brand:** ROOCK (Rust Offline Orchestrated Console Kit) · **Author:** deroock (always lowercase) · **Executable:** `roock` · **Tagline:** Your music. Your terminal. Your rules.

## Mission
Implement a working offline local music player in Rust, with a real terminal-native TUI, colored ASCII/Unicode artwork and real-time audio-reactive visualizers. Deliver executable software, not a proposal or mockup.

## Hard constraints
- Rust stable; Ratatui + Crossterm; all UI and filesystem browsing inside an actual terminal. No browser, webview, HTML, Electron, Tauri, external GUI file picker or separate graphical window.
- Native macOS (Apple Silicon and Intel), Linux and Windows Terminal/PowerShell with VT support; no WSL requirement. Target x86_64 and ARM64 where supported; distinguish build-only from runtime-tested targets.
- Offline core; no mandatory external player, CAVA, FFmpeg executable, Python or Node runtime. Any additional codec dependency must be justified, documented and portable.
- Visualize actual playback PCM, never random animation. Preserve audio playback during UI resizing, browsing, scanning and theme changes.
- Never modify or delete original music files. Graceful failure and terminal restoration are mandatory.

## Agent coordination
Use existing Hermes agents and installed brainstorming/planning/testing skills where available. Do not assume any specific delegation API or agent name: discover available capabilities and map roles accordingly. If delegation is unavailable, execute roles sequentially.

| Role | Ownership |
|---|---|
| Lead / integrator | Architecture, shared interfaces, CLI, app state, integration, release gates |
| Audio engineer | Decoder, native output, transport, queue semantics, PCM tap |
| DSP engineer | FFT, waveform, smoothing, synchronization, visualizer data |
| TUI designer / engineer | Layout, file browser UI, artwork, themes, controls, visualization rendering |
| Library engineer | File discovery, metadata, SQLite, playlists, persistence |
| QA / platform engineer | Fixtures, tests, cross-platform CI, compatibility matrix, docs, release validation |

Lead first inspects repository, environment and available agents; agents brainstorm architecture and agree on shared contracts before parallel edits. Assign disjoint files or isolated worktrees if supported; never overwrite another agent's work. Lead alone coordinates Cargo.toml/Cargo.lock and shared interfaces. Each agent reports changed files, commands run, results, blockers and integration requirements. Review interfaces, merge, test, then proceed through milestones. Treat ROOCK_TASKS.json as companion execution manifest, not a substitute for this brief. If only this Markdown is supplied, use the milestones below.

## Preferred technology
Ratatui, Crossterm, Rodio/CPAL (choose one coherent output architecture), Symphonia for decoding, RustFFT, Lofty for metadata, image for artwork, WalkDir, Clap, Serde/TOML, directories, Rusqlite (prefer portable bundled SQLite), anyhow/thiserror, tracing and unicode-width. Verify current stable crate APIs, codec features, licensing and native build requirements before pinning compatible versions. Avoid duplicate decoding and unnecessary dependencies. Commit Cargo.lock.

## Functional specification
### File access and formats
- `O` opens internal file browser; navigate directories, parent/root, Windows drives; show names, extensions and sizes; hidden-file toggle, search, multiselect, add to queue or replace queue; remember last directory. Handle Unicode, spaces, permission errors, symlink loops and large directories.
- Open single/multiple files and folders, recursively when requested; asynchronous scans with progress and cancellation. Welcome view when library is empty.
- CLI: `roock`, `roock song.mp3`, `roock song.flac other.wav`, `roock /path/to/music`, `roock --directory /path/to/music`, `roock --recursive /path/to/music`, `roock --theme cyberpunk --visualizer spectrum`; Windows paths must work natively.
- Required formats: MP3, FLAC, WAV, Ogg Vorbis, AAC (including ADTS), M4A (AAC), AIFF. High priority: Opus (Ogg), ALAC (M4A). Optional: WavPack, WMA, DSD. Verify container AND codec support; investigate portable alternatives if a required codec is missing. Never advertise untested formats; report any unmet requirement as a blocker, not a silent downgrade. Reject DRM/encrypted or corrupted files gracefully.

### Playback
Play/pause/resume/stop, next/previous, relative and absolute seek, duration and position, volume 0–100%, mute, shuffle, repeat off/one/all, automatic next track, queue management, device error recovery; output device selection where supported. Use streaming decoding and bounded buffers. Position must reflect playback rather than decoder read-ahead. No blocking IO, allocation-heavy work or FFT in real-time audio callbacks. Reset state on seek/track change; prevent stale samples and events.

### DSP and visualizers
Tap actual PCM from playback pipeline. Use bounded ring buffer, separate DSP worker, Hann window, configurable FFT (default 4096), logarithmic bands (default 64), range 20 Hz to min(20 kHz, Nyquist), stereo analysis, attack/release smoothing, sensitivity, normalization, peak hold. Align visualization with audible playback as practical; document latency. On pause/silence decay naturally or stop; reset on seek/track change. Drop visual frames rather than block audio.
Modes: vertical spectrum bars, stereo waveform (Braille/ASCII), mirrored spectrum, circular spectrum (correct character aspect ratio), oscilloscope, waterfall/spectrogram. `V` cycles modes, `F` toggles fullscreen. Default 30 FPS, configurable 15–60; reduce idle rendering.

### Terminal visual design
Retro-futuristic, dark, clean box drawing, colored ASCII and Unicode blocks, responsive layout, keyboard-first; optional mouse. True Color with 256/16-color and monochrome/ASCII fallbacks. Support full, compact and fullscreen visualizer modes; handle tiny terminals safely.

```text
╭─ A U R A ───────────────────────────────────────────────╮
│ LIBRARY          │ NOW PLAYING                          │
│ ▸ All tracks     │ ░▒▓████▓▒░  Track / Artist           │
│   Albums         │ ▒██░░░░██▒  Album / Codec / Rate     │
│   Artists        ├──────────────────────────────────────┤
│   Favorites      │ SPECTRUM / FFT                       │
│   Playlists      │    ▂▅█▇▅▃▆█▅▂▃▆▅▃▂▁                │
│   Open files     │ 20Hz      250Hz      1kHz     20kHz   │
├──────────────────┴──────────────────────────────────────┤
│ 01:42 ━━━━━━━━━●────────────────── 04:03   VOL 70%      │
│ [O] Open [SPACE] Play [V] Visualizer [/] Search [Q] Quit │
╰─────────────────────────────────────────────────────────╯
```

Artwork: extract embedded cover, preserve aspect ratio accounting for terminal cell dimensions, cache scaled/rendered art, ANSI colored ASCII and half-block renderer; Braille, pixel blocks and monochrome modes; vinyl/cassette fallback. No graphics protocol required (Sixel/Kitty optional). Themes: Cyberpunk, Matrix, Dracula, Sunset, Monochrome, Nord, Gruvbox, Catppuccin and optional album-adaptive colors; TOML configuration, instant switching.

### Metadata and library
Title, artist, album, album artist, track/disc number, year, genre, duration, codec, sample rate, bit depth when meaningful, bitrate, channels, size, path and cover. Missing metadata falls back to filename; never fabricate. SQLite library: all tracks, artists, albums, genres, folders, favorites, recent history; search/sort, deduplication, moved/deleted file handling, CRUD/reorder playlists, M3U/M3U8 import/export. Store references to files, not copies. Support 10,000 tracks as a benchmark target.

### Controls
Space play/pause; O file browser; Enter confirm/play; Esc close/back; Up/K and Down/J navigate; Left/H and Right/L seek in playback context; N/P next/previous; +/- volume; M mute; V visualizer; F fullscreen; T theme; S shuffle; R repeat; A enqueue; D remove queue item; B favorite; / search; Tab/Shift+Tab switch panel; ? help; Q quit; Ctrl+C graceful exit. Context-aware input (typing and file browsing must not trigger global playback shortcuts accidentally); configurable bindings.

### Persistence
Use platform-appropriate config/data directories. TOML config and SQLite as appropriate; persist theme, visualizer, volume, last directory, library, playlists, favorites, history, queue, track/position, shuffle and repeat. Optional session restore; do not unexpectedly autoplay unless configured. Validate config and fall back safely on invalid values.

## Architecture contracts
Suggested modules: `main`, `cli`, `app`, `config`, `events`, `audio/{decoder,output,player,queue,buffer}`, `audio/dsp/{fft,spectrum,waveform,smoothing}`, `library/{scanner,metadata,database,playlist}`, `ui/{layout,file_browser,artwork,player,library,queue,search,help,theme,visualizers}`, `input/keybindings`.

Flow: file -> decoder -> playback PCM -> native audio output; bounded PCM tap -> DSP worker -> latest visualizer snapshot -> Ratatui. Define typed transport commands, playback events, PCM frames (sample rate/channels/track generation/timing), track metadata and visualizer snapshots before parallel implementation. Audio owns transport; UI owns rendering and input; scanner/database workers must not block render loop. Keep platform-specific code behind small interfaces.

## Milestones and gates
1. **M1 MVP:** project, native playback, required codec verification, internal browser, file/folder import, transport, queue, progress, actual FFT spectrum, terminal cleanup. Must be usable before visual polish.
2. **M2 Visual experience:** artwork, metadata, six modes, themes, responsive layouts, fullscreen/compact views, visualizer settings.
3. **M3 Library:** SQLite, search, playlists, favorites, history, persistence, M3U/M3U8.
4. **M4 Release:** platform validation, error handling, performance benchmarks, automated tests, CI, docs, native release artifacts.
5. **M5 Optional:** equalizer, ReplayGain, gapless playback, crossfade, local LRC lyrics, media keys, sleep timer, notifications, optional integrations disabled by default. Do not block core release on these.

## Quality and acceptance
- Build and execute actual application in a terminal; no GUI or browser. File selection, playback and visualization must operate end-to-end offline.
- Test supported format/container pairs using original synthetic fixtures; test FFT with known sine frequencies, stereo signals and silence. Test pause, seek, stale sample reset, queue/repeat/shuffle, invalid files, paths, large scans, terminal resizing and restoration.
- Use RAII terminal guard; restore raw mode, alternate screen and cursor on normal exit, Ctrl+C, recoverable failure and panic unwinding where possible. Log to file, not active TUI. Handle audio-device absence, errors, invalid config and small terminals.
- Measure CPU/RAM, frame rate and large-library responsiveness; do not claim unmeasured results. Prioritize continuous playback over UI speed.
- Run `cargo fmt --all -- --check`, `cargo build --locked`, `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo build --release --locked` after lockfile creation. Fix failures or document explicit blockers. Run milestone-specific tests and integration review before advancing.
- CI: native macOS ARM64/x86_64, Linux x86_64, Windows x86_64; Linux/Windows ARM64 where practical. Distinguish compile, automated tests and actual terminal/audio hardware smoke tests. A headless CI run is not proof of audible output. Document Linux native audio development/runtime dependencies and Windows/macOS toolchain prerequisites.

## Deliverables and execution policy
Working repo, Rust source, Cargo.toml/Cargo.lock, themes, tests/fixtures, CI workflows, README (installation, CLI, shortcuts, screenshots from real application), codec compatibility matrix, measured performance where available, known limitations and native release instructions/artifacts. Use an appropriate license only if authorized; otherwise flag license selection as pending. Keep a progress log with task IDs, status, evidence and blockers. Never mark a feature complete using a mock or unexecuted test. Never fabricate screenshots, build results or platform validation. Do not install system packages, publish releases, or push remote changes without authorization when required. Continue independent work when blocked and report actionable blockers.

Start now: inspect repository and tools, map existing agents, agree on contracts, implement M1, compile and test. Do not stop at brainstorming or pseudocode. Iterate through the remaining gates as the environment permits.
