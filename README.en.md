[简体中文](README.md) | **English**

# Decimen Optical Transfer — Rust native sender

A native, screen-to-camera **sender only** compatible with the original
`decimen-optical-transfer` browser receiver. It does not open a WebView and does
not need a network connection at runtime.

The first native milestone provides:

- the v3 wire header and DCF2 file container;
- the same systematic-carousel XOR fountain stream as the TypeScript sender;
- fixed-mask, byte-mode QR generation and integer rasterization;
- a native `egui` desktop window for live QR display;
- system Chinese fonts via egui-cjk-font 0.2 adapted for egui 0.38.1;
- the original 1, 2, 4 and 6-code layouts: live mode staggers cell updates, while
  video mode tiles the complete group into each video frame;
- offline MP4 generation through a pinned, checksum-verified FFmpeg executable;
- a command-line video generator used by integration tests and automation.

The receiver is intentionally out of scope: point an unmodified Decimen web
receiver at either the native live window or the generated MP4.

## Requirements

- Rust 1.95 or newer
- platform build tools required by `eframe`
- a Chinese font such as Microsoft YaHei, PingFang SC or Noto Sans CJK SC
- on Debian/Ubuntu, install `fonts-noto-cjk` for Chinese text and `libfontconfig1-dev libfreetype6-dev` for development
- network access **only while running `fetch-ffmpeg` or building a release**

The application does not search `PATH` and does not use a system FFmpeg.

## Run on macOS

```bash
cd /Users/xavier/Codes/personal/decimen-optical-transfer-rust-client
cargo run -p xtask -- fetch-ffmpeg
cargo run -p decimen-sender
```

`fetch-ffmpeg` selects the host target, downloads the pinned archive, verifies
its SHA-256, extracts the executable to `vendor/ffmpeg/ffmpeg-builds-2/<target>/`, and checks
that it is FFmpeg without `--enable-nonfree`.

Client CI downloads minimal FFmpeg 9.0.3 binaries from [ffmpeg-builds-2](https://github.com/cnwxi/decimen-optical-transfer-rust-client/releases/tag/ffmpeg-builds-2).
This build encodes raw RGBA frames as H.264 MP4. To rebuild, run the
`Build minimal FFmpeg` workflow. Publish verified binaries, sources, build script and
license under a new prerelease tag, then update the version, tag and SHA-256
digests in `crates/decimen-ffmpeg/src/lib.rs`.

To inspect the bundled executable:

```bash
cargo run -p xtask -- doctor
```

## Generate an MP4 without the GUI

```bash
cargo run -p decimen-cli -- video \
  /path/to/input.bin /tmp/input.decimen.mp4 \
  --frame-bytes 2953 --scale 4 --fps 10 --cycles 2 --grid 4 --ecc L
```

The native encoder renders complete QR frames and streams raw RGBA into the
bundled FFmpeg process. It does not wait for real-time playback duration.

## Live mode and video mode

1. Choose a file in the native window.
2. Choose **实时二维码** or **离线生成 MP4**.
3. Set bytes/frame, QR error correction, code layout and frame rate.
4. Start live display, or choose an output path and generate the MP4.

The live generator runs on a worker thread and a bounded queue. When a slow
machine cannot generate at the requested rate, the last complete QR remains
on screen; partial frames are never shown.

Live mode uses the original display-size control and scales the complete grid
to fit the window. Pixels/module is a file-export setting only and controls the
module resolution written into a video.

## Receive a file

### Scan with a phone

1. Open the [Decimen web receiver](https://decimen.app/receive/) in your phone’s browser. Tap **Start camera** and allow camera access.
2. Point the camera at the live QR codes or the MP4 as it plays. Keep every code in view and hold the phone steady until the transfer finishes.

### Use OBS Virtual Camera on a computer

If the QR codes are on the same computer, OBS Studio can feed the screen directly to the web receiver without recording a video first.

1. In OBS, add a Window Capture or Display Capture source and select the window or screen showing the sender or video player.
2. Fit all QR codes and their white borders in the frame. Keep the receiver page out of the capture. Click **Start Virtual Camera**.
3. Open the [Decimen web receiver](https://decimen.app/receive/), click **Start camera**, and allow camera access. Under **Receive settings**, select **OBS Virtual Camera** and check that the preview shows the codes.
4. Start live transmission or play the MP4 from the beginning. Stop the virtual camera in OBS once the transfer finishes.

## Compatibility contract

Compatibility is tested against values produced by the original TypeScript
implementation, not only against Rust round trips:

- v3 wire-frame SHA-256 vectors for systematic and repair frames;
- the byte-exact DCF2 container hash;
- SHA-256 verification after container unpacking;
- a QR raster decode test using an independent decoder.

Run the native checks:

```bash
cargo test -p decimen-core -p decimen-qr
cargo check --workspace
```

## Bundle a release

```bash
cargo build --release -p decimen-sender
cargo run -p xtask -- bundle
```

The output is `dist/<target>/`: the native sender executable, the exact
verified FFmpeg executable beside it, this README and third-party notices.

For another target:

```bash
cargo run -p xtask -- fetch-ffmpeg --target x86_64-unknown-linux-gnu
cargo build --release -p decimen-sender --target x86_64-unknown-linux-gnu
cargo run -p xtask -- bundle --target x86_64-unknown-linux-gnu
```

Supported release targets are:

- `aarch64-apple-darwin`
- `x86_64-apple-darwin`
- `x86_64-unknown-linux-gnu`
- `aarch64-unknown-linux-gnu`
- `x86_64-pc-windows-msvc`

FFmpeg covers all five targets. Client CI builds four, excluding Linux arm64.
Select `verify_only` on a manual run to test packaging without creating a tag or release.

## Current fidelity and limits

- Files are supported; text-snippet composition and OS share sheets are not
  implemented yet.
- MP4 uses H.264 with all-intra frames (`-g 1`, CRF 12) to keep changing QR
  modules crisp. Files are correspondingly larger than ordinary motion video.
- macOS currently produces a runnable folder rather than a signed `.app`;
  Windows signing/installers and Linux packages are release-engineering work
  still to add.

See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) before distributing builds.

