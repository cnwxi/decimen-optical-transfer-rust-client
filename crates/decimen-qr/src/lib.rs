use decimen_core::StreamEncoder;
use qrcodegen::{Mask, QrCode, QrCodeEcc, QrSegment, Version};

pub const QUIET_ZONE: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorLevel {
    Low,
    Medium,
    Quartile,
    High,
}

impl ErrorLevel {
    fn as_qrcodegen(self) -> QrCodeEcc {
        match self {
            Self::Low => QrCodeEcc::Low,
            Self::Medium => QrCodeEcc::Medium,
            Self::Quartile => QrCodeEcc::Quartile,
            Self::High => QrCodeEcc::High,
        }
    }
}

pub struct RenderedCode {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
    pub version: u8,
    pub modules: usize,
}

/// Grid shape used by the original sender: 1×1, 1×2, 2×2, or 2×3.
pub fn grid_dims(count: usize) -> Result<(usize, usize), String> {
    if count == 0 {
        return Err("a QR grid needs at least one cell".to_owned());
    }
    let cols = (count as f64).sqrt().floor() as usize;
    let rows = count.div_ceil(cols);
    if cols * rows != count {
        return Err(format!("grid count {count} does not fill a rectangle"));
    }
    Ok((cols, rows))
}

/// Tile already-rasterized codes into one RGBA frame. Each cell keeps its own
/// quiet zone, so adjacent quiet zones merge exactly as in the original export.
pub fn tile_grid(cells: &[RenderedCode]) -> Result<RenderedCode, String> {
    let (cols, rows) = grid_dims(cells.len())?;
    let first = cells
        .first()
        .ok_or_else(|| "a QR grid needs at least one cell".to_owned())?;
    if cells
        .iter()
        .any(|cell| cell.width != first.width || cell.height != first.height)
    {
        return Err("all QR cells in a grid must have identical dimensions".to_owned());
    }
    let width = first.width * cols;
    let height = first.height * rows;
    let mut rgba = vec![255u8; width * height * 4];
    for (index, cell) in cells.iter().enumerate() {
        let ox = (index % cols) * first.width;
        let oy = (index / cols) * first.height;
        for y in 0..first.height {
            let src = y * first.width * 4;
            let dst = ((oy + y) * width + ox) * 4;
            rgba[dst..dst + first.width * 4]
                .copy_from_slice(&cell.rgba[src..src + first.width * 4]);
        }
    }
    Ok(RenderedCode {
        width,
        height,
        rgba,
        version: first.version,
        modules: first.modules,
    })
}

pub struct QrStream {
    encoder: StreamEncoder,
    level: ErrorLevel,
    version: Option<u8>,
}

fn rasterize(qr: &QrCode, version: u8, scale: usize) -> Result<RenderedCode, String> {
    if scale == 0 {
        return Err("QR scale must be at least one pixel per module".to_owned());
    }
    let modules = qr.size() as usize;
    let side_modules = modules + QUIET_ZONE * 2;
    let width = side_modules * scale;
    let height = width;
    let mut rgba = vec![255u8; width * height * 4];

    for y in 0..modules {
        for x in 0..modules {
            if qr.get_module(x as i32, y as i32) {
                for py in 0..scale {
                    let row = ((y + QUIET_ZONE) * scale + py) * width;
                    for px in 0..scale {
                        let at = (row + (x + QUIET_ZONE) * scale + px) * 4;
                        rgba[at] = 0;
                        rgba[at + 1] = 0;
                        rgba[at + 2] = 0;
                    }
                }
            }
        }
    }
    Ok(RenderedCode {
        width,
        height,
        rgba,
        version,
        modules,
    })
}

impl QrStream {
    pub fn new(encoder: StreamEncoder, level: ErrorLevel) -> Self {
        Self {
            encoder,
            level,
            version: None,
        }
    }

    pub fn encoder(&self) -> &StreamEncoder {
        &self.encoder
    }

    fn make_qr(&mut self, bytes: &[u8]) -> Result<(QrCode, u8), String> {
        let segment = QrSegment::make_bytes(bytes);
        let ecc = self.level.as_qrcodegen();
        let mask = Mask::new(4);
        if let Some(version) = self.version {
            let version = Version::new(version);
            let qr = QrCode::encode_segments_advanced(
                &[segment],
                ecc,
                version,
                version,
                Some(mask),
                false,
            )
            .map_err(|e| e.to_string())?;
            return Ok((qr, version.value()));
        }

        for number in 1..=40 {
            let version = Version::new(number);
            if let Ok(qr) = QrCode::encode_segments_advanced(
                std::slice::from_ref(&segment),
                ecc,
                version,
                version,
                Some(mask),
                false,
            ) {
                self.version = Some(number);
                return Ok((qr, number));
            }
        }
        Err("frame does not fit in a version-40 QR code at this error-correction level".to_owned())
    }

    pub fn rasterize(&mut self, seq: u32, scale: usize) -> Result<RenderedCode, String> {
        let wire = self.encoder.frame(seq);
        let (qr, version) = self.make_qr(&wire)?;
        rasterize(&qr, version, scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use decimen_core::parse_frame;

    #[test]
    fn the_rasterizer_produces_a_decodable_qr_in_byte_mode() {
        let qr =
            QrCode::encode_segments(&[QrSegment::make_bytes(b"HELLO DECIMEN")], QrCodeEcc::Low)
                .unwrap();
        let image = rasterize(&qr, 1, 4).unwrap();
        let mut image =
            rqrr::PreparedImage::prepare_from_greyscale(image.width, image.height, |x, y| {
                image.rgba[(y * image.width + x) * 4]
            });
        let grids = image.detect_grids();
        assert_eq!(grids.len(), 1);
        let (_, decoded) = grids[0].decode().unwrap();
        assert_eq!(decoded.as_bytes(), b"HELLO DECIMEN");
    }

    #[test]
    fn parsed_frames_use_the_wire_v3_header() {
        let encoder = StreamEncoder::from_frame_bytes(&[7; 30], 52, 9);
        let frame = encoder.frame(0);
        let (header, block) = parse_frame(&frame).unwrap();
        assert_eq!(header.k, 1);
        assert_eq!(block, &[7; 30]);
    }

    #[test]
    fn grids_tile_same_sized_codes_in_portrait_or_square_shapes() {
        let encoder = StreamEncoder::from_frame_bytes(b"grid test", 500, 9);
        let mut stream = QrStream::new(encoder, ErrorLevel::Low);
        for count in [1, 2, 4, 6] {
            let cells: Vec<_> = (0..count)
                .map(|seq| stream.rasterize(seq as u32, 2).unwrap())
                .collect();
            let (cols, rows) = grid_dims(count).unwrap();
            let grid = tile_grid(&cells).unwrap();
            assert_eq!(grid.width, cols * cells[0].width);
            assert_eq!(grid.height, rows * cells[0].height);
        }
    }
}
