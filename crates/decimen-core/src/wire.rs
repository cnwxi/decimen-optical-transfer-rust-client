pub const HEADER_LEN: usize = 22;
pub const WIRE_VERSION: u8 = 3;
pub const MAGIC: [u8; 2] = [0xd1, 0xc3];
pub const MAX_FILE_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_SOURCE_BLOCKS: usize = u16::MAX as usize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    pub flags: u8,
    pub session_id: u16,
    pub seq: u32,
    pub k: u16,
    pub block_len: u16,
    pub total_len: u32,
    pub payload_fnv: u32,
}

pub fn block_length(frame_bytes: usize) -> usize {
    frame_bytes.saturating_sub(HEADER_LEN)
}

pub fn pack_frame(header: FrameHeader, block: &[u8]) -> Vec<u8> {
    assert_eq!(block.len(), header.block_len as usize);
    let mut out = Vec::with_capacity(HEADER_LEN + block.len());
    out.extend_from_slice(&MAGIC);
    out.push(WIRE_VERSION);
    out.push(header.flags);
    out.extend_from_slice(&header.session_id.to_le_bytes());
    out.extend_from_slice(&header.seq.to_le_bytes());
    out.extend_from_slice(&header.k.to_le_bytes());
    out.extend_from_slice(&header.block_len.to_le_bytes());
    out.extend_from_slice(&header.total_len.to_le_bytes());
    out.extend_from_slice(&header.payload_fnv.to_le_bytes());
    out.extend_from_slice(block);
    out
}

pub fn parse_frame(bytes: &[u8]) -> Option<(FrameHeader, &[u8])> {
    if bytes.len() <= HEADER_LEN || bytes[..2] != MAGIC || bytes[2] != WIRE_VERSION {
        return None;
    }
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let u32_at =
        |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let header = FrameHeader {
        flags: bytes[3],
        session_id: u16_at(4),
        seq: u32_at(6),
        k: u16_at(10),
        block_len: u16_at(12),
        total_len: u32_at(14),
        payload_fnv: u32_at(18),
    };
    if bytes.len() != HEADER_LEN + header.block_len as usize {
        return None;
    }
    Some((header, &bytes[HEADER_LEN..]))
}

pub trait Fnv1a {
    fn fnv1a(&self) -> u32;
}

impl Fnv1a for [u8] {
    fn fnv1a(&self) -> u32 {
        let mut hash = 0x811c_9dc5u32;
        for byte in self {
            hash ^= u32::from(*byte);
            hash = hash.wrapping_mul(0x0100_0193);
        }
        hash
    }
}
