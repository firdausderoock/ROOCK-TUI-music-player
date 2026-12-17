# ROOCK

**Rust Offline Orchestrated Console Kit** · by deroock

> Your music. Your terminal. Your rules.

`roock` is an offline music player that runs entirely inside your terminal: internal file browser, native audio
output, colored ASCII/Unicode artwork and audio-reactive visualizers driven by the actual playback PCM.
No browser, no GUI window, no ffmpeg/CAVA/Python/Node at runtime.

## Install / build

Requires Rust stable (tested 1.100.1).

```sh
cargo build --release --locked
./target/release/roock            # Windows: target\release\roock.exe
```

Platform prerequisites:

| Platform | Build needs | Runtime |
|---|---|---|
| macOS (ARM64, x86_64) | Xcode Command Line Tools | CoreAudio (built in) |
| Linux | `pkg-config`, ALSA headers (`libasound2-dev` / `alsa-lib-devel`) | ALSA (PulseAudio/PipeWire via their ALSA plugins) |
| Windows 10/11 | MSVC build tools | WASAPI; Windows Terminal or PowerShell with VT support |

SQLite is compiled in (`rusqlite` `bundled`); no system library needed.

## Usage

```sh
roock                                   # welcome screen, press O to browse
roock song.mp3
roock song.flac other.wav
roock /path/to/music                    # folder, one level
roock --recursive /path/to/music        # folder and subfolders
roock --directory /path/to/music
roock --theme cyberpunk --visualizer spectrum
roock --no-autoplay ~/Music             # queue without starting playback
```

Themes: `cyberpunk matrix dracula sunset monochrome nord gruvbox catppuccin`.
Visualizers: `spectrum waveform mirror circular oscilloscope waterfall`.

## Controls

| Key | Action | Key | Action |
|---|---|---|---|
| Space | play / pause | O | file browser |
| Enter | play selected | Esc | close / back |
| ↑/K ↓/J | navigate | ←/H →/L | seek ∓5 s (Shift: 30 s) |
| N / P | next / previous | + / − | volume |
| M | mute | X | stop |
| V | cycle visualizer | F | fullscreen visualizer |
| T | cycle theme | C | cycle artwork style |
| S | shuffle | R | repeat off / all / one |
| D / Del | remove from queue | Ctrl+↑/↓ | move queue item |
| B | favorite | / | search |
| Tab / Shift+Tab | switch panel | ? | help |
| Q / Ctrl+C | quit | | |

File browser: ↑↓ move, Enter play/open, ← parent, Space select, `a` enqueue, `A` select all, `.` hidden files,
`/` filter, `~` home, `\` root (Windows: drive list), Esc close. Typing in the browser never triggers playback keys.

## Codec compatibility

Measured by `cargo test --test codecs` on synthetic fixtures (`scripts/gen_fixtures.sh`; L = 440 Hz, R = 1 kHz):
each file is decoded in full and both tones are verified by frequency estimation.

| Format | Container | Codec | Status |
|---|---|---|---|
| MP3 | MPEG | MP3 | ✅ decoded, tones verified |
| FLAC | FLAC | FLAC | ✅ |
| WAV | RIFF | PCM | ✅ |
| Ogg Vorbis | Ogg | Vorbis | ✅ |
| Ogg Opus | Ogg | Opus (pure-Rust `symphonia-opus`) | ✅ |
| AAC | ADTS | AAC-LC | ✅ |
| M4A | MP4 | AAC-LC | ✅ |
| M4A | MP4 | ALAC | ✅ |
| AIFF | AIFF | PCM | ✅ |
| WavPack | WV | WavPack | ❌ not supported (no decoder in stack) |
| WMA, DSD | — | — | ❌ not supported |

HE-AAC (SBR/PS) is not decoded by symphonia's AAC-LC decoder; such files play as AAC-LC core or fail. DRM-protected
or corrupt files are rejected with a status message and skipped.

## Architecture

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Short version: symphonia decoder thread → bounded SPSC ring →
cpal output callback → device; the same callback copies PCM into a lock-free tap read by a separate DSP thread
(Hann window, FFT 4096, 64 log bands, attack/release, peak hold) that publishes snapshots to the Ratatui loop.

Visualizer latency ≈ FFT window/2 (≈43 ms at 4096 / 48 kHz) + one DSP tick + one UI frame + device buffer.

## Files

- Config: `config.toml` in the platform config dir (macOS `~/Library/Application Support/dev.deroock.roock/`,
  Linux `~/.config/roock/`, Windows `%APPDATA%\deroock\roock\config\`). Invalid values fall back to defaults.
- Log: `roock.log` in the platform data dir (never printed into the TUI).
- ROOCK never modifies or deletes your music files; the library stores paths only.

## Screens

Real captures of the release binary driven through a pseudo-terminal (`scripts/smoke_pty.py`, text only, colors
stripped) are in [docs/captures/](docs/captures/).

## Development

```sh
cargo fmt --all -- --check
cargo build --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked
```

`tests/engine.rs` plays ~1.6 s at 5 % volume when an output device exists and skips otherwise. Headless CI proves
compilation and decoding, not audible output.

## License

Pending owner decision.
