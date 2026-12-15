use std::io::{Read, Write};

use flate2::Compression as GzipLevel;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};

use crate::wire::{MAX_FILE_BYTES, MAX_SOURCE_BLOCKS, block_length};

const FILE_HEADER_LEN: usize = 49;
const FILE_MAGIC: &[u8; 4] = b"DCF2";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    None,
    Gzip,
}

pub struct PackedOpticalFile {
    pub container: Vec<u8>,
    pub compression: Compression,
    pub original_size: usize,
    pub transmitted_size: usize,
}

pub struct OpticalFile {
    pub name: String,
    pub media_type: String,
    pub bytes: Vec<u8>,
    pub sha256: [u8; 32],
    pub compression: Compression,
}

fn safe_file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "transfer.bin".to_owned()
    } else {
        cleaned
    }
}

fn precompressed(media_type: &str) -> bool {
    let media = media_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if media.starts_with("video/") {
        return true;
    }
    if let Some(subtype) = media.strip_prefix("image/") {
        return !matches!(
            subtype,
            "bmp" | "x-ms-bmp" | "svg+xml" | "tiff" | "x-icon" | "vnd.microsoft.icon"
        );
    }
    if let Some(subtype) = media.strip_prefix("audio/") {
        return !matches!(
            subtype,
            "wav" | "x-wav" | "wave" | "vnd.wave" | "aiff" | "x-aiff" | "basic" | "l16"
        );
    }
    if media.starts_with("application/vnd.openxmlformats-officedocument.")
        || media.starts_with("application/vnd.oasis.opendocument.")
        || media.ends_with("+zip")
    {
        return true;
    }
    matches!(
        media.as_str(),
        "application/gzip"
            | "application/java-archive"
            | "application/vnd.rar"
            | "application/x-7z-compressed"
            | "application/x-brotli"
            | "application/x-bzip"
            | "application/x-bzip2"
            | "application/x-gzip"
            | "application/x-lzma"
            | "application/x-rar-compressed"
            | "application/x-xz"
            | "application/x-zip-compressed"
            | "application/zip"
            | "application/zstd"
    )
}

fn gzip(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = GzEncoder::new(Vec::new(), GzipLevel::default());
    encoder.write_all(bytes)?;
    encoder.finish()
}

fn gunzip(bytes: &[u8], expected: usize) -> Result<Vec<u8>, String> {
    let decoder = GzDecoder::new(bytes);
    let mut out = Vec::with_capacity(expected.min(1024 * 1024));
    let mut limited = decoder.take(expected as u64 + 1);
    limited.read_to_end(&mut out).map_err(|e| e.to_string())?;
    if out.len() != expected {
        return Err(format!(
            "decompressed length mismatch: expected {expected}, got {}",
            out.len()
        ));
    }
    Ok(out)
}

pub fn pack_file(name: &str, media_type: &str, bytes: &[u8]) -> Result<PackedOpticalFile, String> {
    if bytes.is_empty() {
        return Err("the file is empty".to_owned());
    }
    if bytes.len() > MAX_FILE_BYTES {
        return Err("the file is larger than 64 MB".to_owned());
    }
    let name = safe_file_name(name);
    let media = if media_type.trim().is_empty() {
        "application/octet-stream"
    } else {
        media_type.trim()
    };
    if name.len() > u16::MAX as usize || media.len() > u16::MAX as usize {
        return Err("the file name or media type is too long".to_owned());
    }

    let sha: [u8; 32] = Sha256::digest(bytes).into();
    let compressed = if bytes.len() >= 768 && !precompressed(media) {
        gzip(bytes).map_err(|e| e.to_string())?
    } else {
        Vec::new()
    };
    let use_gzip = !compressed.is_empty() && compressed.len() + 64 < bytes.len();
    let (compression, transmitted) = if use_gzip {
        (Compression::Gzip, compressed.as_slice())
    } else {
        (Compression::None, bytes)
    };

    let mut container =
        Vec::with_capacity(FILE_HEADER_LEN + name.len() + media.len() + transmitted.len());
    container.extend_from_slice(FILE_MAGIC);
    container.push(u8::from(use_gzip));
    container.extend_from_slice(&(name.len() as u16).to_le_bytes());
    container.extend_from_slice(&(media.len() as u16).to_le_bytes());
    container.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    container.extend_from_slice(&(transmitted.len() as u32).to_le_bytes());
    container.extend_from_slice(&sha);
    container.extend_from_slice(name.as_bytes());
    container.extend_from_slice(media.as_bytes());
    container.extend_from_slice(transmitted);
    Ok(PackedOpticalFile {
        container,
        compression,
        original_size: bytes.len(),
        transmitted_size: transmitted.len(),
    })
}

pub fn unpack_file(container: &[u8]) -> Result<OpticalFile, String> {
    if container.len() < FILE_HEADER_LEN || &container[..4] != FILE_MAGIC {
        return Err("not a DCF2 container".to_owned());
    }
    let u16_at = |at: usize| u16::from_le_bytes([container[at], container[at + 1]]) as usize;
    let u32_at = |at: usize| {
        u32::from_le_bytes([
            container[at],
            container[at + 1],
            container[at + 2],
            container[at + 3],
        ]) as usize
    };
    let compression = match container[4] {
        0 => Compression::None,
        1 => Compression::Gzip,
        _ => return Err("unknown compression mode".to_owned()),
    };
    let name_len = u16_at(5);
    let media_len = u16_at(7);
    let original_size = u32_at(9);
    let transmitted_size = u32_at(13);
    let data_at = FILE_HEADER_LEN + name_len + media_len;
    if original_size == 0
        || original_size > MAX_FILE_BYTES
        || transmitted_size == 0
        || transmitted_size > MAX_FILE_BYTES
        || data_at + transmitted_size != container.len()
    {
        return Err("container length mismatch".to_owned());
    }
    let transmitted = &container[data_at..];
    let bytes = match compression {
        Compression::None if transmitted.len() == original_size => transmitted.to_vec(),
        Compression::None => return Err("uncompressed length mismatch".to_owned()),
        Compression::Gzip => gunzip(transmitted, original_size)?,
    };
    let sha: [u8; 32] = container[17..49].try_into().unwrap();
    if Sha256::digest(&bytes).as_slice() != sha {
        return Err("SHA-256 mismatch".to_owned());
    }
    Ok(OpticalFile {
        name: safe_file_name(
            std::str::from_utf8(&container[FILE_HEADER_LEN..FILE_HEADER_LEN + name_len])
                .map_err(|_| "invalid UTF-8 file name")?,
        ),
        media_type: std::str::from_utf8(&container[FILE_HEADER_LEN + name_len..data_at])
            .map_err(|_| "invalid UTF-8 media type")?
            .to_owned(),
        bytes,
        sha256: sha,
        compression,
    })
}

pub fn ensure_stream_capacity(payload_len: usize, frame_bytes: usize) -> Result<(), String> {
    let block_len = block_length(frame_bytes);
    if block_len == 0 {
        return Err("frame size does not leave room for payload".to_owned());
    }
    let k = payload_len.div_ceil(block_len);
    if k > MAX_SOURCE_BLOCKS {
        return Err(format!(
            "{payload_len} bytes needs {k} blocks at {frame_bytes} bytes/frame; the protocol limit is {MAX_SOURCE_BLOCKS}. Increase bytes/frame."
        ));
    }
    Ok(())
}
