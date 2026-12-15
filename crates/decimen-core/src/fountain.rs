use crate::wire::{Fnv1a, FrameHeader, HEADER_LEN, MAX_SOURCE_BLOCKS, block_length, pack_frame};

pub fn cycle_length(k: usize) -> usize {
    2 * k
}

fn frame_seed(session_id: u16, seq: u32) -> u32 {
    let session = (u32::from(session_id).wrapping_add(1)).wrapping_mul(0x9e37_79b1);
    let sequence = seq.wrapping_add(0x85eb_ca6b);
    let mut h = session ^ sequence;
    h = (h ^ (h >> 13)).wrapping_mul(0xc2b2_ae35);
    h ^ (h >> 16)
}

fn splitmix32(mut state: u32) -> impl FnMut() -> u32 {
    move || {
        state = state.wrapping_add(0x9e37_79b9);
        let mut z = state;
        z = (z ^ (z >> 16)).wrapping_mul(0x21f0_aaad);
        z = (z ^ (z >> 15)).wrapping_mul(0x735a_2d97);
        z ^ (z >> 15)
    }
}

fn repair_indices(k: usize, session_id: u16, seq: u32) -> Vec<usize> {
    let mut random = splitmix32(frame_seed(session_id, seq));
    let degree = ((4 + random() % 21) as usize).min(k);
    let mut selected = Vec::with_capacity(degree);
    while selected.len() < degree {
        let block = random() as usize % k;
        if !selected.contains(&block) {
            selected.push(block);
        }
    }
    selected
}

pub fn frame_composition(k: usize, session_id: u16, seq: u32) -> Vec<usize> {
    let pos = seq as usize % cycle_length(k);
    if pos < k {
        vec![pos]
    } else {
        repair_indices(k, session_id, seq)
    }
}

pub struct StreamEncoder {
    pub k: usize,
    pub block_len: usize,
    pub session_id: u16,
    pub total_len: usize,
    payload_fnv: u32,
    blocks: Vec<u8>,
}

impl StreamEncoder {
    pub fn new(payload: &[u8], block_len: usize, session_id: u16) -> Self {
        assert!(block_len > 0);
        let k = payload.len().div_ceil(block_len).max(1);
        assert!(k <= MAX_SOURCE_BLOCKS);
        let mut blocks = vec![0; k * block_len];
        blocks[..payload.len()].copy_from_slice(payload);
        Self {
            k,
            block_len,
            session_id,
            total_len: payload.len(),
            payload_fnv: payload.fnv1a(),
            blocks,
        }
    }

    pub fn from_frame_bytes(payload: &[u8], frame_bytes: usize, session_id: u16) -> Self {
        Self::new(payload, block_length(frame_bytes), session_id)
    }

    pub fn frame(&self, seq: u32) -> Vec<u8> {
        let mut block = vec![0u8; self.block_len];
        for index in frame_composition(self.k, self.session_id, seq) {
            let source = &self.blocks[index * self.block_len..(index + 1) * self.block_len];
            for (out, byte) in block.iter_mut().zip(source) {
                *out ^= byte;
            }
        }
        pack_frame(
            FrameHeader {
                flags: 0,
                session_id: self.session_id,
                seq,
                k: self.k as u16,
                block_len: self.block_len as u16,
                total_len: self.total_len as u32,
                payload_fnv: self.payload_fnv,
            },
            &block,
        )
    }

    pub fn frame_bytes(&self) -> usize {
        HEADER_LEN + self.block_len
    }
}
