# Third-party notices

This application is licensed under AGPL-3.0-or-later.

## Noto Sans SC

The native interface embeds the variable `NotoSansSC[wght].ttf` font from the
Google Fonts Noto CJK project. It is licensed under the SIL Open Font License
1.1. The complete license is stored at `assets/fonts/OFL.txt` and is included
in the source distribution. The font is embedded into the executable so
Chinese labels work identically on macOS, Windows and Linux without relying on
platform fonts.

## FFmpeg and x264

Release bundles contain a standalone FFmpeg executable mirrored byte-for-byte
in this repository's `ffmpeg-builds-1` prerelease. The original provider
snapshots are:

- macOS arm64: `ffmpeg.martin-riedl.de`, snapshot
  `N-129895-g2e35c08f41`
- macOS x86_64: `ffmpeg.martin-riedl.de`, snapshot
  `N-122320-g38e89fe502`
- Linux and Windows: BtbN/FFmpeg-Builds tag
  `autobuild-2026-12-14-12-45`, build `N-129980-g60a52807d7`

The builds enable GPL mode and libx264. They do not use `--enable-nonfree`.
Exact source URLs, archive sizes and SHA-256 digests are recorded in
`crates/decimen-ffmpeg/src/lib.rs`. `xtask fetch-ffmpeg` refuses an archive
whose compressed digest differs, and the runtime refuses an executable whose
configuration reports `--enable-nonfree`.

FFmpeg is licensed under the GNU General Public License version 3 for these
configuration flags. x264 is licensed under GPL-2.0-or-later. Corresponding
source and build information are published by:

- <https://ffmpeg.org/download.html>
- <https://www.martin-riedl.de/>
- <https://github.com/BtbN/FFmpeg-Builds>
- <https://code.videolan.org/videolan/x264>

Anyone distributing a bundled build must preserve the applicable license and
source-offer obligations and include the license texts supplied by the build
provider. This file is a notice, not legal advice.

## Rust crates

License texts and source links for Rust dependencies are available from their
crate metadata and `Cargo.lock`. Run `cargo metadata` or a license-report tool
before publishing binaries.

