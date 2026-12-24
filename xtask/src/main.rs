use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use decimen_ffmpeg::{
    FFMPEG_BUILD, FFMPEG_VERSION, RELEASE_ASSETS, bundled_candidates, host_target, release_asset,
    verify_ffmpeg,
};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};

fn workspace_root() -> Result<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| anyhow!("workspace root unavailable"))
}

fn executable_name(target: &str) -> &'static str {
    if target.contains("windows") {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    }
}

fn binary_dir(root: &Path, target: &str) -> PathBuf {
    root.join("vendor/ffmpeg").join(FFMPEG_BUILD).join(target)
}

fn fetch_one(target: &str) -> Result<PathBuf> {
    let asset = release_asset(target)
        .ok_or_else(|| anyhow!("no pinned FFmpeg asset for target {target}"))?;
    let url = asset.url();
    eprintln!("fetching FFmpeg {FFMPEG_VERSION}: {url}");
    let response = ureq::get(&url)
        .call()
        .context("downloading pinned FFmpeg")?;
    let mut compressed = Vec::new();
    response
        .into_reader()
        .read_to_end(&mut compressed)
        .context("reading downloaded FFmpeg archive")?;
    let digest = format!("{:x}", Sha256::digest(&compressed));
    if digest != asset.sha256 {
        bail!(
            "FFmpeg archive checksum mismatch: expected {}, got {digest}",
            asset.sha256
        );
    }

    let mut unpacked = Vec::new();
    GzDecoder::new(Cursor::new(compressed))
        .read_to_end(&mut unpacked)
        .context("decompressing FFmpeg")?;
    let root = workspace_root()?;
    let dir = binary_dir(&root, target);
    fs::create_dir_all(&dir)?;
    let destination = dir.join(executable_name(target));
    let temporary = destination.with_extension("download");
    fs::write(&temporary, unpacked)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o755))?;
    }
    fs::rename(&temporary, &destination)?;
    if target == host_target()? {
        verify_ffmpeg(&destination)?;
    }
    eprintln!("verified and installed {}", destination.display());
    Ok(destination)
}

fn bundle(target: &str) -> Result<()> {
    let root = workspace_root()?;
    let ffmpeg = binary_dir(&root, target).join(executable_name(target));
    if !ffmpeg.is_file() {
        fetch_one(target)?;
    }
    let executable = if target.contains("windows") {
        "decimen-sender.exe"
    } else {
        "decimen-sender"
    };
    let cross_built = root
        .join("target")
        .join(target)
        .join("release")
        .join(executable);
    let built = if cross_built.is_file() {
        cross_built
    } else {
        root.join("target/release").join(executable)
    };
    if !built.is_file() {
        bail!(
            "{} is missing; build it first with `cargo build --release -p decimen-sender --target {target}`",
            built.display()
        );
    }
    let output = root.join("dist").join(target);
    fs::create_dir_all(&output)?;
    fs::copy(&built, output.join(executable))?;
    fs::copy(&ffmpeg, output.join(executable_name(target)))?;
    fs::copy(root.join("README.md"), output.join("README.md"))?;
    fs::copy(root.join("LICENSE"), output.join("LICENSE"))?;
    fs::copy(
        root.join("licenses/FFmpeg-GPL-2.0.txt"),
        output.join("LICENSE-FFmpeg.txt"),
    )?;
    fs::copy(
        root.join("THIRD_PARTY_NOTICES.md"),
        output.join("THIRD_PARTY_NOTICES.md"),
    )?;
    fs::copy(
        root.join("vendor/egui-cjk-font/LICENSE-MIT"),
        output.join("LICENSE-egui-cjk-font.txt"),
    )?;
    eprintln!(
        "bundled native sender and fixed FFmpeg {FFMPEG_VERSION} in {}",
        output.display()
    );
    Ok(())
}

fn target_arg() -> Result<String> {
    let args: Vec<String> = std::env::args().collect();
    let position = args.iter().position(|arg| arg == "--target");
    if let Some(position) = position {
        return args
            .get(position + 1)
            .cloned()
            .ok_or_else(|| anyhow!("--target needs a Rust target triple"));
    }
    if let Ok(target) = std::env::var("TARGET")
        && !target.is_empty()
    {
        return Ok(target);
    }
    host_target()
}

fn main() -> Result<()> {
    let command = std::env::args().nth(1).unwrap_or_default();
    let target = target_arg()?;
    match command.as_str() {
        "fetch-ffmpeg" => {
            fetch_one(&target)?;
        }
        "list-ffmpeg" => {
            for asset in RELEASE_ASSETS {
                println!("{:<28} {} {}", asset.target, asset.sha256, asset.url());
            }
        }
        "bundle" => bundle(&target)?,
        "doctor" => {
            let path = bundled_candidates()
                .into_iter()
                .find(|path| path.is_file())
                .ok_or_else(|| anyhow!("bundled FFmpeg is not installed"))?;
            println!("{}", verify_ffmpeg(&path)?);
            println!("{}", path.display());
        }
        _ => bail!(
            "usage: cargo run -p xtask -- <fetch-ffmpeg|list-ffmpeg|doctor|bundle> [--target TRIPLE]"
        ),
    }
    Ok(())
}
