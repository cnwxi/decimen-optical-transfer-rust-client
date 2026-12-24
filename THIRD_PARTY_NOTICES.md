# Third-party notices

This application is licensed under AGPL-3.0-or-later.

## System fonts

The app loads installed fonts at runtime. It bundles no CJK font files.
The MIT-licensed [egui-cjk-font 0.2.0](https://crates.io/crates/egui-cjk-font/0.2.0)
is patched in `vendor/egui-cjk-font` for egui 0.38.1, explicit Chinese UI
language selection and font collection indices. See `LICENSE-egui-cjk-font.txt`
in the release folder.

## FFmpeg and x264

The separate FFmpeg 9.0.3 executable is compiled with GPL support and static
x264 (31e19f92f00c7003fa115047ce50978bc98c3a0d), without nonfree components.
The resulting executable is distributed under GPL version 2 or later.
See `LICENSE-FFmpeg.txt` in the release folder.

Download the [corresponding source, build script, license and hashes](https://github.com/cnwxi/decimen-optical-transfer-rust-client/releases/tag/ffmpeg-builds-2).
The upstream projects are [FFmpeg](https://ffmpeg.org/) and
[x264](https://code.videolan.org/videolan/x264). Redistributors must make
corresponding source available and preserve the license notices.

## Rust crates

License texts and source links for Rust dependencies are available from their
crate metadata and `Cargo.lock`. Run `cargo metadata` or a license-report tool
before publishing binaries.

