#!/usr/bin/env sh
# Build local release archives for the host's macOS/Linux targets into dist/.
# Usage: scripts/package.sh [target-triple ...]   (default: host target)
# Never publishes anything; upload is a manual, authorized step.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
targets=${*:-$(rustc -vV | sed -n 's/^host: //p')}
mkdir -p dist
for t in $targets; do
  cargo build --release --locked --target "$t"
  name="roock-$version-$t"
  stage="dist/$name"
  mkdir -p "$stage"
  cp "target/$t/release/roock" README.md "$stage/"
  tar -C dist -czf "dist/$name.tar.gz" "$name"
  rm -r "$stage"
  (cd dist && shasum -a 256 "$name.tar.gz" > "$name.tar.gz.sha256")
  echo "dist/$name.tar.gz"
done
