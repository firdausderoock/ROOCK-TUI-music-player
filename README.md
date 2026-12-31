# ROOCK

**Rust Offline Orchestrated Console Kit** · by deroock

> Your music. Your terminal. Your rules.

`roock` is an offline music player that runs entirely inside your terminal: internal file browser, native audio
output and audio-reactive ASCII/Unicode visualizers driven by the actual playback PCM.
No browser, no GUI window, no ffmpeg/CAVA/Python/Node at runtime.

## Preview

![Orbit listening view: song details on the left, audio-reactive 3D ASCII torus on the right](docs/preview/orbit.svg)

| Library | Spectrum |
|---|---|
| ![Library console with sidebar, queue and transport (aura theme)](docs/preview/library.svg) | ![Spectrum visualizer focused (catppuccin-mocha theme)](docs/preview/spectrum.svg) |
| **Fullscreen Orbit** | **Compact 50×15** |
| ![Fullscreen Orbit (gruvbox theme)](docs/preview/fullscreen.svg) | ![Compact Orbit layout at 50 by 15 (nord theme)](docs/preview/compact.svg) |

Rendered from the real UI code with demo tracks
(`COLORTERM=truecolor cargo test --test readme_preview -- --ignored`).

## Install / build

**macOS first** (Apple Silicon and Intel, macOS 11+). Linux and Windows support is planned for a later release;
the code is portable but not yet tested there.

Download `roock-<version>-universal-apple-darwin.tar.gz` (runs natively on both Mac types), check it against
its `.sha256`, unpack, then:

```sh
xattr -d com.apple.quarantine roock   # binary is ad-hoc signed, not notarized
./roock
```

From source (Rust stable, tested 1.100.1; Xcode Command Line Tools):

```sh
cargo build --release --locked
./target/release/roock
scripts/package.sh                # dist/: arm64, x86_64 and universal tarballs + sha256
```

Platform prerequisites:

| Platform | Build needs | Runtime |
|---|---|---|
| macOS (ARM64, x86_64) — supported | Xcode Command Line Tools | CoreAudio (built in) |
| Linux — planned | `pkg-config`, ALSA headers (`libasound2-dev` / `alsa-lib-devel`) | ALSA (PulseAudio/PipeWire via their ALSA plugins) |
| Windows 10/11 — planned | MSVC build tools | WASAPI; Windows Terminal or PowerShell with VT support |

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
roock --list-devices                    # audio outputs
roock --device "AirPods" song.flac      # pick an output for this run (name or part of it)
```

Themes (cycle order for `T`): `aura` (default), `cyberpunk matrix dracula sunset monochrome nord gruvbox
gruvbox-light catppuccin-mocha catppuccin-macchiato catppuccin-frappe catppuccin-latte`. `catppuccin` still loads
as `catppuccin-mocha`. Colours downgrade to 256, 16 or none (`NO_COLOR`) to suit the terminal; light themes paint
their own background.
Visualizers (cycle order for `V`): `orbit` (default), `spectrum waveform mirror circular oscilloscope waterfall`.

## Controls

| Key | Action | Key | Action |
|---|---|---|---|
| Space | play / pause | O | file browser |
| Enter | play selected | Esc | close / back |
| ↑/K ↓/J | navigate | ←/H →/L | seek ∓5 s (Shift: 30 s) |
| N / P | next / previous | + / − | volume |
| M | mute | X | stop |
| V | cycle visualizer | F | fullscreen visualizer |
| T | cycle theme | Esc | back to listening |
| S | shuffle | R | repeat off / all / one |
| D / Del | remove from queue | Ctrl+↑/↓ | move queue item |
| B | favorite | / | search |
| Tab / Shift+Tab | switch panel | ? | help |
| Q / Ctrl+C | quit | | |

Queue panel (Shift+Tab from the listening view, or ↑/↓): `d`/Del removes the marked items, or the cursor item when
none are marked; `c`/Insert marks an item (✓, count in the title); `K`/`J` move; `u` undoes the last remove or
clear (one level, back at the original positions); `C` clears everything except the playing track after a y/n.
Removing the playing track stops playback. The footer lists these keys while the queue has focus.

Play next: `e` in library track lists and in the file browser puts the marked tracks (or the cursor track, or a
folder scanned recursively) right after the current track, in on-screen order, so they play next even with
shuffle on. Inside a playlist `e` stays Export; use `E` there (`E` also works everywhere else). Adding to the queue
skips files that are already queued (same file, symlinks resolved), and play next moves them up next instead of
duplicating them. The status line reports the result, e.g. `Added 12 songs to queue · 3 already queued · 2 skipped`
(skipped = unsupported, hidden or unreadable files in a scanned folder).

File browser: ↑↓ move, Enter play/open, ← parent, Space select, `a` enqueue, `e` play next, `p` add to playlist (a folder is
scanned recursively like the library: audio only, hidden skipped; Esc cancels the scan), `A` select all,
`.` hidden files, `/` filter, `~` home, `\` root (Windows: drive list), Esc close. Typing in the browser never
triggers playback keys.

Library panel (Tab): views All tracks · Albums · Artists · Genres · Folders · Favorites · Recent · Playlists.
Enter opens/plays, Esc/← back, `a`/`A` enqueue one/all, `e`/`E` play next, `s` sort. Playlists: `n` new,
`r` rename, `x` delete, `D` remove item, `K`/`J` reorder, `w` save queue as playlist, `e` export M3U8,
`i` import M3U/M3U8. `/` live search (title, artist, album, genre, path); search and name prompts take every key.

Adding to a playlist: in any track list `p` adds the marked tracks (or the cursor track), `P` adds every listed
track, `c`/Insert marks a track (✓, count in the title). Pick a playlist by number or name, or type a new name.
Tracks append in on-screen order (folders: files first, natural sort, folder by folder). Before writing, ROOCK
checks for duplicates: the same file (symlinks resolved) or a similar track (same title and artist tags,
length within 2 s; a file without a title tag never counts as similar). Enter skips them, `r` replaces them
(same file moves to the end, a similar file is swapped in at the old position, e.g. MP3 → FLAC), `e`
reviews each (`s` skip, `r` replace, `b` keep both), Esc cancels.
More than 200 tracks asks first. `w` onto an existing name offers append or replace. `u` undoes the last add,
replace or duplicate removal; `U` inside a playlist removes repeated files (first kept). In library track
lists `p`/`P` add to a playlist; previous track stays on `p` everywhere else.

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
  playlist_duplicates = "ask"        # ask | skip | replace (replace = same file only; similar files are skipped)

  [keys]                              # must stay at the end of the file
  next = ["ctrl+right", "]"]
  previous = ["ctrl+left", "["]
  favorite = ["shift+y"]
  ```

  Actions: `quit play_pause stop next previous seek_back seek_forward seek_back_long seek_forward_long
  volume_up volume_down mute visualizer fullscreen theme shuffle repeat open remove mark undo_remove clear_queue
  move_up move_down favorite search help`. `mark`, `undo_remove` and `clear_queue` act only while the queue
  panel has focus. `artwork` is retired: old configs still load and the entry is ignored. Keys: a character,
  `space enter esc tab up down left right pageup pagedown home end delete insert backspace f1…f12`, with optional
  `ctrl+ alt+ shift+`. Bad entries are logged and skipped.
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

## Listening view

Normal launch opens Orbit: title, artist, album, format and next two tracks on the left; a shaded ASCII torus on
the right. Orbit uses playback DSP data, freezes on pause, and quiets at silence. There is no cover art or
thumbnail. `F` shows Orbit fullscreen. `V` and `--visualizer` still select the other visualizers. Tab opens the
library, Shift+Tab or an arrow opens the queue, and Esc returns to listening. Old `visualizer` and `artwork` config
values still load but do not replace Orbit.

## Screens

- **Listening (launch, Esc), 40x12 and larger:** the Listening view above.
- **Console (Library, Queue or Visualizer focus):** one rounded frame. The header (brand, play state, shuffle,
  repeat) sits in the top border and key hints in the bottom border. Hairline rules split the sections:
  - **110x32 and wider (W ≥ 96):** a library sidebar (8 views and Open file or folder) above the queue, now
    playing text, the visualizer, a 2-row transport (`12 / 248`, `⏮ ⏸ ⏭`) and a `›` status row.
  - **80x20 to W 95:** the same without the sidebar. Tab shows the library list.
  - **Below 80x20:** a compact stack: now-playing line, queue, visualizer and transport. Listening also falls
    back to this below 40x12.
- `F`: fullscreen visualizer.
- **Volume:** `VOL 70%` (or `VOL MUTE`) has one fixed spot on every screen, including fullscreen: the
  second-to-last row, at the right. `+`, `-` and `M` update it in place; only the help and file browser
  overlays cover it.

Design spec: [docs/design/UI_SPEC.md](docs/design/UI_SPEC.md). The PTY captures of the release binary in
[docs/captures/](docs/captures/) (`scripts/smoke_pty.py`, text only, colors stripped) predate Orbit: they show
the console layout (some with the retired cover art), not the Listening view.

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

## Roadmap

See [docs/ROADMAP.md](docs/ROADMAP.md). Lyrics (embedded, `.lrc`, optional LRCLIB lookup) are planned for v0.4.

## License

Licensed under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE).

"ROOCK", "deroock" and the ◈ logo are trademarks of deroock and are not covered by the license.
Forks are welcome under a different name; see [TRADEMARKS.md](TRADEMARKS.md).
