#!/usr/bin/env bash
# Run in an empty build directory, or supply the two verified source archives there.
set -eo pipefail
export LC_ALL=C
prefix="$PWD/prefix"
jobs=${JOBS:-4}
x264=31e19f92f00c7003fa115047ce50978bc98c3a0d
version=9.0.3
checksum=(shasum -a 256)
if command -v sha256sum >/dev/null; then checksum=(sha256sum); fi
fetch() {
  if [[ ! -f $1 ]]; then
    curl -fsSL --retry 4 "$2" -o "$1"
  fi
  printf '%s  %s\n' "$3" "$1" | "${checksum[@]}" -c -
  tar xf "$1"
}
fetch ffmpeg.tar.xz "https://ffmpeg.org/releases/ffmpeg-$version.tar.xz" ca9648b3add91f598ae8fecdddc18d8e58adc210efff22fd14a3ed39664aa7da
fetch x264.tar.gz "https://codeload.github.com/mirror/x264/tar.gz/$x264" d053c9d86988d6bc78237ca5205865c5ddf99c98ef4cd9927eec8f6d388f6dd9

(
  cd "x264-$x264"
  ./configure --prefix="$prefix" --enable-static --disable-cli --disable-opencl \
    --bit-depth=8 --chroma-format=420 --extra-cflags=-Os
  make -j"$jobs" install
)
export PKG_CONFIG_PATH="$prefix/lib/pkgconfig"
(
  cd "ffmpeg-$version"
  extra=()
  if [[ ${MSYSTEM:-} == MINGW64 ]]; then
    extra+=(--extra-ldflags=-static)
  fi
  ./configure "${extra[@]}" --prefix="$prefix" --disable-autodetect --disable-everything \
    --disable-doc --disable-debug --disable-network --disable-avdevice \
    --disable-ffprobe --enable-small --enable-static --disable-shared \
    --enable-gpl --enable-libx264 --pkg-config-flags=--static \
    --enable-protocol=file,pipe --enable-demuxer=rawvideo --enable-decoder=rawvideo \
    --enable-filter=scale,format --enable-encoder=libx264 --enable-muxer=mp4
  make -j"$jobs" install-progs
)
cp "ffmpeg-$version/COPYING.GPLv2" GPL-2.0.txt
# Exercise the sender's exact pipe and faststart settings.
dd if=/dev/zero bs=16384 count=3 2>/dev/null | "$prefix/bin/ffmpeg" \
  -hide_banner -loglevel error -y -f rawvideo -pixel_format rgba -video_size 64x64 \
  -framerate 10 -i pipe:0 -an -c:v libx264 -preset veryfast -crf 12 \
  -pix_fmt yuv420p -g 1 -movflags +faststart test.mp4
test -s test.mp4
