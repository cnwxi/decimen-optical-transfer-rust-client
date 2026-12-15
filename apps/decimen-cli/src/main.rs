use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use decimen_core::{StreamEncoder, cycle_length, ensure_stream_capacity, pack_file};
use decimen_ffmpeg::{RawVideoEncoder, bundled_ffmpeg};
use decimen_qr::{ErrorLevel, QrStream, RenderedCode, grid_dims, tile_grid};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 || args[1] != "video" {
        bail!(
            "usage: decimen-cli video INPUT OUTPUT.mp4 [--frame-bytes N] [--scale N] [--fps N] [--cycles N] [--grid 1|2|4|6] [--ecc L|M|Q|H]"
        );
    }
    let input = PathBuf::from(&args[2]);
    let output = PathBuf::from(&args[3]);
    let mut frame_bytes = 2953usize;
    let mut scale = 4usize;
    let mut fps = 10usize;
    let mut cycles = 2usize;
    let mut grid = 1usize;
    let mut level = ErrorLevel::Low;
    let mut at = 4;
    while at < args.len() {
        let value = args
            .get(at + 1)
            .ok_or_else(|| anyhow!("{} needs a value", args[at]))?;
        match args[at].as_str() {
            "--frame-bytes" => frame_bytes = value.parse()?,
            "--scale" => scale = value.parse()?,
            "--fps" => fps = value.parse()?,
            "--cycles" => cycles = value.parse()?,
            "--grid" => grid = value.parse()?,
            "--ecc" => {
                level = match value.to_ascii_uppercase().as_str() {
                    "L" => ErrorLevel::Low,
                    "M" => ErrorLevel::Medium,
                    "Q" => ErrorLevel::Quartile,
                    "H" => ErrorLevel::High,
                    _ => bail!("--ecc must be L, M, Q, or H"),
                }
            }
            other => bail!("unknown option {other}"),
        }
        at += 2;
    }

    let bytes = std::fs::read(&input).with_context(|| format!("reading {}", input.display()))?;
    let name = input
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("transfer.bin");
    let packed = pack_file(name, "application/octet-stream", &bytes).map_err(anyhow::Error::msg)?;
    ensure_stream_capacity(packed.container.len(), frame_bytes).map_err(anyhow::Error::msg)?;
    let encoder = StreamEncoder::from_frame_bytes(&packed.container, frame_bytes, 0x1234);
    grid_dims(grid).map_err(anyhow::Error::msg)?;
    let qr_frames = cycle_length(encoder.k) * cycles;
    let total = qr_frames.div_ceil(grid);
    let ffmpeg = bundled_ffmpeg()?;
    let mut stream = QrStream::new(encoder, level);
    let first = render_grid(&mut stream, 0, grid, scale)?;
    println!(
        "K={} QR frames={} video frames={} QR=V{} {}x{} @ {} fps",
        stream.encoder().k,
        qr_frames,
        total,
        first.version,
        first.width,
        first.height,
        fps
    );
    let mut video = RawVideoEncoder::spawn(&ffmpeg, &output, first.width, first.height, fps)?;
    video.write_frame(&first.rgba)?;
    for frame_index in 1..total {
        let image = render_grid(&mut stream, frame_index * grid, grid, scale)?;
        video.write_frame(&image.rgba)?;
        if frame_index % 20 == 0 || frame_index + 1 == total {
            println!("{}/{}", frame_index + 1, total);
        }
    }
    let path = video.finish()?;
    println!("saved {}", path.display());
    ensure_mp4(&path)?;
    Ok(())
}

fn render_grid(
    stream: &mut QrStream,
    first_seq: usize,
    grid: usize,
    scale: usize,
) -> Result<RenderedCode> {
    let cells: Vec<_> = (0..grid)
        .map(|offset| stream.rasterize((first_seq + offset) as u32, scale))
        .collect::<Result<_, _>>()
        .map_err(anyhow::Error::msg)?;
    tile_grid(&cells).map_err(anyhow::Error::msg)
}

fn ensure_mp4(path: &Path) -> Result<()> {
    let bytes = std::fs::read(path)?;
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        bail!("FFmpeg did not produce an MP4 container");
    }
    Ok(())
}
