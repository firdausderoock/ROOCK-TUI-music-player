#!/usr/bin/env sh
# Build local release archives for the host's macOS/Linux targets into dist/.
# Usage: scripts/package.sh [target-triple ...]
#   default on macOS: aarch64 + x86_64 + universal; elsewhere: host target.
# Never publishes anything; upload is a manual, authorized step.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ "$#" -gt 0 ]; then
  targets="$*"
elif [ "$(uname)" = Darwin ]; then
  targets="aarch64-apple-darwin x86_64-apple-darwin"
else
  targets=$(rustc -vV | sed -n 's/^host: //p')
fi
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
# Both macOS targets built: also ship one universal (Intel + Apple Silicon) binary.
a=target/aarch64-apple-darwin/release/roock
x=target/x86_64-apple-darwin/release/roock
if echo "$targets" | grep -q aarch64-apple-darwin && echo "$targets" | grep -q x86_64-apple-darwin; then
  name="roock-$version-universal-apple-darwin"
  mkdir -p "dist/$name"
  lipo -create -output "dist/$name/roock" "$a" "$x"
  cp README.md "dist/$name/"
  tar -C dist -czf "dist/$name.tar.gz" "$name"
  rm -r "dist/$name"
  (cd dist && shasum -a 256 "$name.tar.gz" > "$name.tar.gz.sha256")
  echo "dist/$name.tar.gz"
fi
