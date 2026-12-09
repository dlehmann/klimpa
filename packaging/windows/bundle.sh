#!/usr/bin/env bash
# Collects klimpa.exe with all DLLs and the GStreamer plugins it needs into one folder.
# Runs in an MSYS2 UCRT64 shell after `cargo build --release`.
#
# Usage: bash packaging/windows/bundle.sh <output folder>

set -euo pipefail

out="$1"
prefix="${MINGW_PREFIX:-/ucrt64}"
plugins="$out/lib/gstreamer-1.0"
mkdir -p "$plugins"

cp target/release/klimpa.exe "$out/"
cp "$prefix/libexec/gstreamer-1.0/gst-plugin-scanner.exe" "$out/"

# Plugins for playbin with MP4/H.264/AAC, speed control (scaletempo) and audio output.
for name in coreelements playback typefindfunctions app videoconvertscale videoconvert videoscale \
    audioconvert audioresample volume pbtypes isomp4 audiofx audioparsers autodetect \
    wasapi wasapi2 directsound libav videoparsersbad; do
    file="$prefix/lib/gstreamer-1.0/libgst$name.dll"
    if [[ -f "$file" ]]; then
        cp "$file" "$plugins/"
    fi
done
for required in coreelements playback typefindfunctions app isomp4 libav; do
    [[ -f "$plugins/libgst$required.dll" ]] || { echo "missing GStreamer plugin: $required" >&2; exit 1; }
done

# Every DLL from the MSYS2 prefix that the program or a plugin loads goes next to the exe.
for file in "$out"/*.exe "$plugins"/*.dll; do
    ldd "$file"
done | awk -v p="$prefix/" 'index($3, p) == 1 { print $3 }' | sort -u | while read -r dll; do
    cp -n "$dll" "$out/"
done

if find "$out" -name '*.dll' -o -name '*.exe' | xargs ldd | grep -q 'not found'; then
    echo "unresolved DLLs:" >&2
    find "$out" -name '*.dll' -o -name '*.exe' | xargs ldd | grep 'not found' >&2
    exit 1
fi

# Media folder layout: Klimpa uses the folder it is started from.
mkdir -p "$out/soundfonts" "$out/videos" "$out/loops" "$out/recordings"
cp README.md LICENSE "$out/"
