#!/usr/bin/env bash
# Regenerates synthetic test fixtures (dev-time only; ROOCK never needs ffmpeg at runtime).
# Signal: 2 s stereo, L = 440 Hz sine, R = 1000 Hz sine, 44.1 kHz.
set -euo pipefail
FFMPEG="${FFMPEG:-ffmpeg}"
OUT="$(cd "$(dirname "$0")/.." && pwd)/tests/fixtures"
mkdir -p "$OUT"
SRC=(-f lavfi -i "sine=frequency=440:sample_rate=44100:duration=2" -f lavfi -i "sine=frequency=1000:sample_rate=44100:duration=2" -filter_complex "[0:a][1:a]join=inputs=2:channel_layout=stereo[a]" -map "[a]")
TAGS=(-metadata title="Sine Test" -metadata artist="deroock" -metadata album="ROOCK Fixtures" -metadata track=1 -metadata date=2026 -metadata genre="Test")
enc() { "$FFMPEG" -hide_banner -loglevel error -y "${SRC[@]}" "${TAGS[@]}" "$@"; }
enc -c:a pcm_s16le "$OUT/sine.wav"
enc -c:a flac "$OUT/sine.flac"
enc -c:a libmp3lame -b:a 128k "$OUT/sine.mp3"
enc -c:a libvorbis -q:a 3 "$OUT/sine.ogg"
enc -c:a libopus -b:a 96k "$OUT/sine.opus"
enc -c:a aac -b:a 128k -f adts "$OUT/sine.aac"
enc -c:a aac -b:a 128k "$OUT/sine.m4a"
enc -c:a alac "$OUT/sine_alac.m4a"
enc -c:a pcm_s16be "$OUT/sine.aiff"
enc -c:a wavpack "$OUT/sine.wv"
# Untagged file: metadata must fall back to filename.
"$FFMPEG" -hide_banner -loglevel error -y "${SRC[@]}" -map_metadata -1 -c:a pcm_s16le "$OUT/untagged file ü.wav"
# 64x64 gradient cover embedded in an MP3.
"$FFMPEG" -hide_banner -loglevel error -y -f lavfi -i "gradients=s=64x64:c0=0xff00ff:c1=0x00ffff:n=2,trim=end_frame=1" -frames:v 1 "$OUT/cover.png"
"$FFMPEG" -hide_banner -loglevel error -y -i "$OUT/sine.mp3" -i "$OUT/cover.png" -map 0:a -map 1:v -c copy -id3v2_version 3 -metadata:s:v title="Album cover" -metadata:s:v comment="Cover (front)" "$OUT/sine_cover.mp3"
# Corrupt file with an audio extension.
head -c 4096 /dev/urandom > "$OUT/corrupt.mp3"
ls -la "$OUT"
