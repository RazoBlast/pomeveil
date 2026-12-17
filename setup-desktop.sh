#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
[[ $(uname -sm) == "Linux x86_64" ]] || { echo 'Requires x86-64 Linux.' >&2; exit 1; }
out="$PWD/.desktop-tools"
work="$PWD/target/desktop"
mkdir -p "$work/cache" "$out/gst"
export TMPDIR="$work" XDG_CACHE_HOME="$work/cache"
cd "$work"
fetch() {
    local file=$1 url=$2 hash=$3
    [[ $hash =~ ^[a-f0-9]{64}$ ]]
    if ! printf '%s  %s\n' "$hash" "$file" | sha256sum -c --status; then
        curl --proto '=https' --proto-redir '=https' --fail --location --retry 2 -o "$file" "$url"
    fi
    printf '%s  %s\n' "$hash" "$file" | sha256sum -c -
}
fetch drive.zip https://downloads.rclone.org/v1.76.1/rclone-v1.76.1-linux-amd64.zip 76e009a1d5d9325eeec3f9e0f6140c48f7b06a8cc66cec4d8ce8f1024ffa6c31
bsdtar -xf drive.zip rclone-v1.76.1-linux-amd64/rclone
install -m755 rclone-v1.76.1-linux-amd64/rclone "$out/rclone"

revision=9f8fa5c47a887717719a9da307f86a1fea085366
fetch mirror.tar.gz "https://codeload.github.com/FDH2/UxPlay/tar.gz/$revision" 5bc86b9f87ad8c3b28847d56544892240bb6d1b65346c475c0df512ca24c7961
bsdtar -xf mirror.tar.gz
cmake -S "UxPlay-$revision" -B build -G Ninja -DCMAKE_BUILD_TYPE=Release -DUSE_MDNS=1
cmake --build build --parallel 6
install -m755 build/uxplay "$out/uxplay"

export GST_PLUGIN_PATH="$out/gst"
if ! gst-inspect-1.0 avdec_aac >/dev/null 2>&1; then
    read -r url digest < <(pacman -Spdd --print-format '%l %h' gst-libav)
    fetch gst.zst "$url" "$digest"
    bsdtar -xf gst.zst usr/lib/gstreamer-1.0/libgstlibav.so
    install -m644 usr/lib/gstreamer-1.0/libgstlibav.so "$out/gst/"
fi
for element in openh264dec h264parse videoconvert videoscale avdec_aac avdec_alac ximagesink pulsesink; do
    gst-inspect-1.0 "$element" >/dev/null
done
