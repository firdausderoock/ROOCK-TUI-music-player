# ROOCK

**Rust Offline Orchestrated Console Kit** · by deroock

> Your music. Your terminal. Your rules.

`roock` is an offline music player that runs entirely inside your terminal: built-in file browser, native audio
output, colored ASCII/Unicode cover art, a SQLite music library with playlists, and audio-reactive visualizers
driven by the PCM that is actually playing. No browser, no GUI window, no ffmpeg/CAVA/Python/Node at runtime,
no account, no network.

```text
 R O O C K   Your music. Your terminal. Your rules.                        ▶ PLAYING  ⇄ SHUF  ↻ OFF  VOL 70%
╭ QUEUE · 1 ───────────────────────────────╮╭ SPECTRUM ────────────────────────────────────────────── ● LIVE ╮
│▶ Sine Test — deroock                00:02││                            ▃       ▃                           │
│                                          ││                            █       █                           │
│                                          ││                          ▅ █     ▆ █                           │
│                                          ││▁ ▁ ▁ ▁ ▁ ▁ ▁ ▁ ▁ ▁ ▁ ▁ ▁ █ █ ▁ ▁ █ █ ▁ ▁ ▁ ▁ ▁ ▁ ▁ ▁ ▁ ▁ ▁ ▁ ▁ │
│                                          ││20Hz          100     250   500     1kHz    2.5k  5k       20kHz│
╰──────────────────────────────────────────╯╰────────────────────────────────────────────────────────────────╯
```

<sub>A real capture (trimmed) of the release binary in a pseudo-terminal. Those two spikes are the test file's
440 Hz and 1 kHz tones, landing where they should on the log axis.</sub>

## Fun facts

- **The name is a backronym.** ROOCK came first (from deroock), and *Rust Offline Orchestrated Console Kit* was
  made to fit it afterwards.
- **It's tuned to A4.** Every test fixture plays 440 Hz (concert A) in the left channel and 1 kHz in the right.
  The codec tests decode each format in full and check that both tones come out at the right frequencies.
- **The visualizer isn't faking it.** Many terminal visualizers animate random bars. ROOCK copies the samples
  from the audio callback into a lock-free ring, and a separate thread runs a 4096-point FFT into 64
  log-spaced bands. If the music is silent, so are the bars.
- **It barely notices it's running.** About 2 % CPU and 27 MB of RAM while playing with the spectrum at 30 FPS,
  and about 0.1 % CPU when paused.
- **10,000 songs in under half a second.** Scanning, tagging and indexing a 10k-file folder into SQLite took
  ≤ 0.47 s in the benchmark. The benchmark cheats a little: it uses 10k hard links to one file.
- **Quitting takes 20 ms,** and your terminal is always handed back clean, even after a panic.
- **One binary, two CPU architectures.** The macOS universal build packs native arm64 and x86_64 code (about
  9 MB together) and doesn't need Rosetta.
- **It never touches your music.** The library stores paths only; nothing ever writes to, renames or deletes
  your audio files.
- **About 9,600 lines of Rust** and 100+ automated tests, from the decoder to the screen.
- **Built by a team of AI agents.** It was planned on a Kanban board and built by
  [Hermes Agent](https://hermes-agent.nousresearch.com) profiles (lead, designer, developer and tester), with
  deroock calling the shots.

## Install

**macOS first** (Apple Silicon and Intel, macOS 11+). Linux and Windows support is planned for a later release;
the code is portable but not yet tested there.

### Option 1: with Cargo (recommended)

You need [Rust](https://rustup.rs) (stable) and the Xcode Command Line Tools (`xcode-select --install`).

```sh
cargo install --locked --git https://github.com/firdausderoock/ROOCK-TUI-music-player
roock ~/Music
```

This installs `roock` into `~/.cargo/bin`, which rustup adds to your `PATH`.

### Option 2: build from source

```sh
git clone https://github.com/firdausderoock/ROOCK-TUI-music-player.git
cd ROOCK-TUI-music-player
cargo build --release --locked
./target/release/roock ~/Music

# optional: make it available everywhere
sudo cp target/release/roock /usr/local/bin/
```

Packaging (maintainers): `scripts/package.sh` writes arm64, x86_64 and universal tarballs plus `.sha256` files
to `dist/`.

### Option 3: prebuilt binary

When a release is published on the [Releases](https://github.com/firdausderoock/ROOCK-TUI-music-player/releases)
page, download `roock-<version>-universal-apple-darwin.tar.gz` (it runs natively on both Mac types) and check it
against its `.sha256`. Then:

```sh
tar xzf roock-*-universal-apple-darwin.tar.gz
xattr -d com.apple.quarantine roock   # the binary is ad-hoc signed, not notarized
./roock
```

### Uninstall

```sh
cargo uninstall roock                 # or: sudo rm /usr/local/bin/roock
rm -rf ~/Library/Application\ Support/dev.deroock.roock   # config, library database, log
```

### Platform prerequisites

| Platform | Build needs | Runtime |
|---|---|---|
| macOS (ARM64, x86_64): supported | Xcode Command Line Tools | CoreAudio (built in) |
| Linux: planned | `pkg-config`, ALSA headers (`libasound2-dev` / `alsa-lib-devel`) | ALSA (PulseAudio/PipeWire via their ALSA plugins) |
| Windows 10/11: planned | MSVC build tools | WASAPI; Windows Terminal or PowerShell with VT support |

SQLite is compiled in (`rusqlite` `bundled`), so no system library is needed.

### First run in 30 seconds

1. Open Terminal (or iTerm2, WezTerm, Ghostty, Kitty or Alacritty). Truecolor terminals look best.
2. Run `roock ~/Music`, or just `roock` and press `O` to browse.
3. Press `Space` to play or pause, `n`/`p` to skip, `+`/`-` for volume, `v` for the next visualizer, `t` for the
   next theme, `Tab` for the library and `?` for help. Press `q` to quit.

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
roock --list-devices                    # audio outputs
roock --device "AirPods" song.flac      # pick an output for this run (name or part of it)
```

Themes: `cyberpunk matrix dracula sunset monochrome nord gruvbox catppuccin`. Press `T` to cycle them live,
start with `--theme <name>`, or set `theme = "nord"` in the config. More themes (aura, all four Catppuccin
flavours, gruvbox-light) and a redesigned layout are in progress on `feature/aura-ui`.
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

Library panel (Tab): views All tracks · Albums · Artists · Genres · Folders · Favorites · Recent · Playlists.
Enter opens/plays, Esc/← back, `a`/`A` enqueue one/all, `p` add to playlist, `s` sort. Playlists: `n` new,
`r` rename, `x` delete, `D` remove item, `K`/`J` reorder, `w` save queue as playlist, `e` export M3U8,
`i` import M3U/M3U8. `/` live search (title, artist, album, genre, path); search and name prompts take every key.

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
  Persistent output device and extra key bindings (added on top of the defaults):

  ```toml
  output_device = "MacBook"          # substring of a name from `roock --list-devices`; missing → system default

  [keys]                              # must stay at the end of the file
  next = ["ctrl+right", "]"]
  previous = ["ctrl+left", "["]
  favorite = ["shift+y"]
  ```

  Actions: `quit play_pause stop next previous seek_back seek_forward seek_back_long seek_forward_long
  volume_up volume_down mute visualizer fullscreen theme artwork shuffle repeat open remove move_up move_down
  favorite search help`. Keys: a character, `space enter esc tab up down left right pageup pagedown home end
  delete backspace f1…f12`, with optional `ctrl+ alt+ shift+`. Bad entries are logged and skipped.
- Log: `roock.log` in the platform data dir (never printed into the TUI).
- ROOCK never modifies or deletes your music files; the library stores paths only.

## Platform status

| Target | Build | Automated tests | Real terminal + audio |
|---|---|---|---|
| macOS ARM64 (`aarch64-apple-darwin`) | ✅ local | ✅ local (incl. real-device engine test) | ✅ pty-driven smoke, CoreAudio 48 kHz |
| macOS x86_64 (`x86_64-apple-darwin`) | ✅ local cross-build | — | ✅ ran under Rosetta 2 (playback + visualizer) |
| macOS universal (`lipo`, x86_64 + arm64) | ✅ `scripts/package.sh` | — | ✅ `--version` / `--list-devices` on both slices |
| Linux x86_64 / ARM64 (planned) | CI workflow written, not yet run | not run | not tested |
| Windows x86_64 / ARM64 (planned) | CI workflow written, not yet run | not run | not tested |

Not yet run on a physical Intel Mac; Rosetta 2 is the evidence for x86_64.

Cross-checking Linux/Windows from macOS stops at the bundled SQLite C build (no target C toolchain); native
CI runners are the intended path. A headless CI run proves compilation and tests, not audible output.

## Performance (measured)

Apple Silicon, release build, `scripts/smoke_pty.py` (CPU% / RSS as reported by `ps`):

| Scenario | Result |
|---|---|
| Playback, spectrum, 30 FPS | ≈ 2 % CPU, 27 MB RSS |
| Playback, fullscreen / other modes | 1.6–1.8 % CPU |
| Paused (idle redraw 4 FPS) | ≈ 0.1 % CPU |
| Import 10,000 files (recursive scan + tags + SQLite upsert) | ≤ 0.47 s until "Added 10000", 34 MB RSS |
| Restore 10,000-track session at startup | ≤ 0.47 s |
| SQLite: insert 10k / re-upsert 10k / 3-word search | 55 ms / 33 ms / 1 ms |
| Quit (terminal restored) | 0.02 s |

The 10k benchmark uses hard links to one 2 s FLAC fixture, so tag reading is best-case.

## Release

`scripts/package.sh [target...]` builds `dist/roock-<version>-<target>.tar.gz` plus a SHA-256 file. CI uploads
per-platform binaries as workflow artifacts. Nothing is published automatically.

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

Not chosen yet. Until a license is added, the code is visible but all rights are reserved by the author.
