#!/usr/bin/env bash
# Screenshots and the demonstration video, played by the application itself on
# the host (same drawing and editing code as the XAP). The timing is the
# host's; it says nothing about speed on hardware. Needs ffmpeg.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${HOST_TARGET:-target}"
out=dist/showcase
rm -rf "$out"; mkdir -p "$out"
cargo build --offline --release -q -p littlecircuit-tools
lctool="$CARGO_TARGET_DIR/release/lctool"
"$lctool" session showcase/shots.txt "$out/screenshots" 2
rm "$out"/screenshots/*.raw
# The encoder of the tools does not compress.
for f in "$out"/screenshots/*.png; do ffmpeg -y -loglevel error -i "$f" "$out/small.png"; mv "$out/small.png" "$f"; done
"$lctool" film showcase/demo.txt | ffmpeg -y -loglevel error -f rawvideo -pixel_format rgb565le -video_size 320x320 -framerate 25 -i - \
  -vf scale=960:960:flags=neighbor -c:v libx264 -crf 18 -pix_fmt yuv420p -movflags +faststart "$out/littlecircuit-demo.mp4"
echo "showcase -> $out"
