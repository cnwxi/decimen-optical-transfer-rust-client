use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

use anyhow::{Context, Result, anyhow, bail};

pub const FFMPEG_VERSION: &str = "9.0.3";
pub const FFMPEG_BUILD: &str = "ffmpeg-builds-2";

#[derive(Debug, Clone, Copy)]
pub struct ReleaseAsset {
    pub target: &'static str,
    pub sha256: &'static str,
}

impl ReleaseAsset {
    pub fn url(&self) -> String {
        format!(
            "https://github.com/cnwxi/decimen-optical-transfer-rust-client/releases/download/{FFMPEG_BUILD}/ffmpeg-{}.gz",
            self.target
        )
    }
}

// Pin the compressed executable for each platform independently of the release metadata.
pub const RELEASE_ASSETS: &[ReleaseAsset] = &[
    ReleaseAsset {
        target: "aarch64-apple-darwin",
        sha256: "0528d68fded1b11fb2f9da029d95518d9d6b0247a4fabebaa95f56de49866ad0",
    },
    ReleaseAsset {
        target: "aarch64-unknown-linux-gnu",
        sha256: "bb4d377bc3414cf51fb16c048cf68a6958d0e6eec08931437d7bce094c0246b5",
    },
    ReleaseAsset {
        target: "x86_64-apple-darwin",
        sha256: "171d85b333e6e2a6c68702e001ac353e6bd11651813706db59f092acf0ce3d77",
    },
    ReleaseAsset {
        target: "x86_64-pc-windows-msvc",
        sha256: "b5a883661edf5a53d65deb1d4593ba5e9415b8c2dd3a4b30b0386a8ac167cff2",
    },
    ReleaseAsset {
        target: "x86_64-unknown-linux-gnu",
        sha256: "e85fe849257f04d585fa4a6bac02385f4c1d7ea8fddbbc911e7245e30bd1e75b",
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
    if let Ok(target) = host_target() {
        paths.push(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../vendor/ffmpeg")
                .join(FFMPEG_BUILD)
                .join(target)
                .join(executable_name()),
        );
    }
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
