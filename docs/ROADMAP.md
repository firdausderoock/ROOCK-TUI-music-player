# Roadmap

ROOCK aims to be the best player for the music you already own: fast, native, and offline by default. Online features are opt-in.

Plans change; this list shows direction, not dates.

## v0.1 — Foundation (done)

- [x] Local playback: MP3, FLAC, WAV, AIFF, Ogg Vorbis/Opus, AAC/M4A, ALAC
- [x] Real FFT visualizers and the audio-reactive 3D ASCII Orbit
- [x] SQLite library, search, playlists, favorites, history
- [x] Themes, configurable keys, output device selection
- [x] macOS builds (Apple Silicon, Intel, universal)

## v0.2 — First release

- [x] License (Apache-2.0)
- [ ] First GitHub Release with macOS binaries
- [ ] Fix the Windows hidden-file tests

## v0.3 — Better library

- [x] Add a whole folder to a playlist
- [ ] Rescan or watch a folder for new songs
- [ ] Theme picker with live preview
- [ ] Gapless playback
- [ ] ReplayGain (consistent loudness between songs)
- [ ] Media keys and macOS Now Playing

## v0.4 — Lyrics

Lookup order:

1. Lyrics embedded in the file's tags
2. A `.lrc` file next to the song (`song.mp3` + `song.lrc`)
3. Online lookup from [LRCLIB](https://lrclib.net), off by default

- [ ] Cache fetched lyrics in the local database, so each song is looked up once
- [ ] Synced lyrics that scroll and highlight the current line beside Orbit
- [ ] `[` / `]` to adjust timing

## v0.5 — Online extras (opt-in)

- [ ] Fix missing tags with MusicBrainz
- [ ] Scrobbling to Last.fm or ListenBrainz

## v1.0 — Stable

- [ ] Linux and Windows builds
- [ ] Homebrew (`brew install roock`)
- [ ] Signed and notarized macOS build

## Later, maybe

- Personal music servers (Navidrome, Jellyfin)
- Internet radio
