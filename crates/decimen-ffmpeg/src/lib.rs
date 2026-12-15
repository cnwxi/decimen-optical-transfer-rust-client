use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};

// Although eugeneware publishes this asset under release tag b6.1.1, the
// embedded executable identifies itself as FFmpeg 6.0. Pin what executes.
pub const FFMPEG_VERSION: &str = "9.x fixed snapshots";

#[derive(Debug, Clone, Copy)]
pub enum Archive {
    GzipExecutable,
    ZipExecutable,
    TarXz,
}

#[derive(Debug, Clone, Copy)]
pub struct ReleaseAsset {
    pub target: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub archive: Archive,
}

// Fixed, checksum-addressed GPL builds mirrored into this repository's own
// prerelease. The original Martin-Riedl and BtbN provider archives are copied
// byte-for-byte, so CI no longer depends on third-party URLs staying online.
// None of these builds enable --enable-nonfree. Builds never consult the
// system PATH: xtask verifies the archive, extracts it, and packaging places
// this executable next to the app.
pub const RELEASE_ASSETS: &[ReleaseAsset] = &[
    ReleaseAsset {
        target: "aarch64-apple-darwin",
        url: "https://github.com/cnwxi/decimen-optical-transfer-rust-client/releases/download/ffmpeg-builds-1/ffmpeg-macos-arm64.zip",
        sha256: "15a432b28852067691481a9a91ecac3fba741c19cc00eff99fcf8a8135a85d20",
        archive: Archive::ZipExecutable,
    },
    ReleaseAsset {
        target: "x86_64-apple-darwin",
        url: "https://github.com/cnwxi/decimen-optical-transfer-rust-client/releases/download/ffmpeg-builds-1/ffmpeg-macos-x64.zip",
        sha256: "6f0736d424b7426f8cbb7bba5c5448d94c976c138c669593b1f40ba534ed192f",
        archive: Archive::ZipExecutable,
    },
    ReleaseAsset {
        target: "x86_64-unknown-linux-gnu",
        url: "https://github.com/cnwxi/decimen-optical-transfer-rust-client/releases/download/ffmpeg-builds-1/ffmpeg-linux-x64.tar.xz",
        sha256: "3feb3aa28724fea2ddf200dd51e578606d8d453b5585129cf59fc78fabbd3854",
        archive: Archive::TarXz,
    },
    ReleaseAsset {
        target: "aarch64-unknown-linux-gnu",
        url: "https://github.com/cnwxi/decimen-optical-transfer-rust-client/releases/download/ffmpeg-builds-1/ffmpeg-linux-arm64.tar.xz",
        sha256: "9156eb6d9d7fc749bdc3deb9e9db5b7434c5beee5fee8bd7b9c8a06c951c815c",
        archive: Archive::TarXz,
    },
    ReleaseAsset {
        target: "x86_64-pc-windows-msvc",
        url: "https://github.com/cnwxi/decimen-optical-transfer-rust-client/releases/download/ffmpeg-builds-1/ffmpeg-windows-x64.zip",
        sha256: "c161229e3f27315f0749fb5e88ecf9f7773c713cf3c62a8228e56e57c75707c0",
        archive: Archive::ZipExecutable,
    },
];

pub fn host_target() -> Result<String> {
    let os = match std::env::consts::OS {
        "macos" => "apple-darwin",
        "linux" => "unknown-linux-gnu",
        "windows" => "pc-windows-msvc",
        other => return Err(anyhow!("unsupported operating system: {other}")),
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "aarch64",
        "x86_64" => "x86_64",
        other => return Err(anyhow!("unsupported architecture: {other}")),
    };
    Ok(format!("{arch}-{os}"))
}

pub fn release_asset(target: &str) -> Option<&'static ReleaseAsset> {
    RELEASE_ASSETS.iter().find(|asset| asset.target == target)
}

fn executable_name() -> &'static str {
    if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    }
}

/// Candidate locations, in strict precedence order. Development runs from the
/// checked-out workspace; installed apps carry ffmpeg beside the executable.
pub fn bundled_candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        paths.push(dir.join(executable_name()));
        paths.push(dir.join("ffmpeg").join(executable_name()));
    }
    paths.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vendor/ffmpeg")
            .join(std::env::consts::ARCH)
            .join(executable_name()),
    );
    paths
}

pub fn bundled_ffmpeg() -> Result<PathBuf> {
    if let Some(path) = bundled_candidates().into_iter().find(|path| path.is_file()) {
        return Ok(path);
    }
    bail!(
        "bundled FFmpeg {FFMPEG_VERSION} was not found. Run `cargo run -p xtask -- fetch-ffmpeg` before building, or `cargo run -p xtask -- bundle` for a distributable folder."
    )
}

pub fn verify_ffmpeg(path: &Path) -> Result<String> {
    let output = Command::new(path)
        .arg("-version")
        .output()
        .with_context(|| format!("could not start bundled FFmpeg at {}", path.display()))?;
    if !output.status.success() {
        bail!(
            "bundled FFmpeg failed to start: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let first = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or("")
        .to_owned();
    if !first.starts_with("ffmpeg version ") {
        bail!("bundled executable is not FFmpeg: `{first}`");
    }
    let version_text = String::from_utf8_lossy(&output.stdout);
    if version_text.contains("--enable-nonfree") {
        bail!("bundled FFmpeg was built with --enable-nonfree and cannot be redistributed");
    }
    Ok(first)
}

pub struct RawVideoEncoder {
    path: PathBuf,
    output: PathBuf,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
}

impl RawVideoEncoder {
    pub fn spawn(
        ffmpeg: &Path,
        output: &Path,
        width: usize,
        height: usize,
        fps: usize,
    ) -> Result<Self> {
        if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
            bail!("H.264 yuv420p output needs even dimensions, got {width}×{height}");
        }
        let mut command = Command::new(ffmpeg);
        command
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "rawvideo",
                "-pixel_format",
                "rgba",
                "-video_size",
                &format!("{width}x{height}"),
                "-framerate",
                &fps.to_string(),
                "-i",
                "pipe:0",
                "-an",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-crf",
                "12",
                "-pix_fmt",
                "yuv420p",
                "-g",
                "1",
                "-movflags",
                "+faststart",
            ])
            .arg(output)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("could not start bundled FFmpeg at {}", ffmpeg.display()))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| anyhow!("FFmpeg stdin unavailable"))?;
        Ok(Self {
            path: ffmpeg.to_owned(),
            output: output.to_owned(),
            child: Some(child),
            stdin: Some(stdin),
        })
    }

    pub fn write_frame(&mut self, rgba: &[u8]) -> Result<()> {
        self.stdin
            .as_mut()
            .ok_or_else(|| anyhow!("video encoder already closed"))?
            .write_all(rgba)
            .context("writing a frame to bundled FFmpeg")
    }

    pub fn cancel(mut self) -> Result<()> {
        drop(self.stdin.take());
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_file(&self.output);
        Ok(())
    }

    pub fn finish(mut self) -> Result<PathBuf> {
        drop(self.stdin.take());
        let result = self
            .child
            .take()
            .ok_or_else(|| anyhow!("video encoder already closed"))?
            .wait_with_output()?;
        if !result.status.success() {
            let stderr = String::from_utf8_lossy(&result.stderr);
            bail!(
                "bundled FFmpeg ({}) failed: {}",
                self.path.display(),
                stderr.trim()
            );
        }
        Ok(self.output.clone())
    }
}

impl Drop for RawVideoEncoder {
    fn drop(&mut self) {
        drop(self.stdin.take());
        if let Some(mut child) = self.child.take()
            && let Ok(None) = child.try_wait()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
