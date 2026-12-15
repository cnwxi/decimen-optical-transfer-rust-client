mod file;
mod fountain;
mod wire;

pub use file::{
    Compression, OpticalFile, PackedOpticalFile, ensure_stream_capacity, pack_file, unpack_file,
};
pub use fountain::{StreamEncoder, cycle_length, frame_composition};
pub use wire::{
    Fnv1a, FrameHeader, HEADER_LEN, MAX_FILE_BYTES, MAX_SOURCE_BLOCKS, WIRE_VERSION, block_length,
    pack_frame, parse_frame,
};

#[cfg(test)]
mod compatibility {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha256_hex(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    #[test]
    fn fountain_wire_frames_match_the_original_typescript_sender() {
        let payload: Vec<u8> = (0..211).map(|i| (i * 73 + 19) as u8).collect();
        let encoder = StreamEncoder::new(&payload, 100, 0x4321);
        let expected = [
            (
                0,
                "abb8557ac794737376b82aedbea9e96987f978b52c7504d6d6da67fca77b77d8",
            ),
            (
                1,
                "c1694c451c5141b1e1e93aea8d38b20c9c2f33b6d8f1a647f265c47faf02ef5d",
            ),
            (
                2,
                "8b9168f517a5ed86f4c688692481a3b08556afdd11ee6711672042c99fa0daa3",
            ),
            (
                3,
                "3d4095704737ea1fd225ddd1dc519499a042b55685438ce370857674bade5232",
            ),
            (
                7,
                "6e3d16e360f0d6993ee23c806dbd5bd616f058abbfc35d95a4db7951a0fac454",
            ),
            (
                8,
                "6049234f5a71e86d04755887c2657da8e6d634036d01b0247749966cfbb31853",
            ),
        ];
        for (seq, digest) in expected {
            assert_eq!(sha256_hex(&encoder.frame(seq)), digest, "seq {seq}");
        }
    }

    #[test]
    fn dc4_container_matches_the_original_typescript_sender() {
        let bytes: Vec<u8> = (0..100).map(|i| (i * 7) as u8).collect();
        let packed = pack_file("../evil/a.bin", "application/octet-stream", &bytes).unwrap();
        assert_eq!(packed.compression, Compression::None);
        assert_eq!(packed.container.len(), 178);
        assert_eq!(
            sha256_hex(&packed.container),
            "2ac5a9fbe47bd0715ecd96cf49d28949daa85fca4243642675a2a57d22839880"
        );
        let restored = unpack_file(&packed.container).unwrap();
        assert_eq!(restored.name, "a.bin");
        assert_eq!(restored.bytes, bytes);
    }
}
