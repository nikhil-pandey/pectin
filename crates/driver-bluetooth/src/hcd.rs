//! The /chosen/pi5-bluetooth-hcd property and the CYW43455 records it describes.
#![forbid(unsafe_code)]

// Fixed Stage 1 reservation and HCD checked by kernel/pack.py.
pub(crate) const ADDRESS: u32 = 0x42ef_0000;
pub(crate) const SIZE: u32 = 63_806;
pub(crate) const CRC32: u32 = 0x4e8b_3271;
const _: () = assert!(SIZE <= 0x42f0_0000 - ADDRESS);

pub fn valid_descriptor(data: &[u8]) -> bool {
    if data.len() != 24 {
        return false;
    }
    // Both 64-bit fields must have zero high words. The final word is reserved.
    let (words, _) = data.as_chunks::<4>();
    words
        .iter()
        .copied()
        .map(u32::from_le_bytes)
        .eq([ADDRESS, 0, SIZE, 0, CRC32, 0])
}

pub struct Record {
    pub opcode: u16,
    pub length: u8,
    pub truncated: bool,
}

/// The aligned reader has copied the header. Count it in the remaining bytes
/// before allowing the reader to fetch the command parameters.
pub fn record(header: &[u8; 3], remaining: u32) -> Record {
    let [low, high, length] = *header;
    Record {
        opcode: u16::from_le_bytes([low, high]),
        length,
        truncated: 3 + u32::from(length) > remaining,
    }
}

#[cfg(test)]
mod tests;
