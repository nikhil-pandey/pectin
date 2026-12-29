//! The /chosen/pi5-bluetooth-hcd property and the CYW43455 records it describes.
#![forbid(unsafe_code)]

pub fn valid_descriptor(data: &[u8], address: u32, size: u32, crc32: u32) -> bool {
    if data.len() != 24 {
        return false;
    }
    // Both 64-bit fields must have zero high words. The final word is reserved.
    let (words, _) = data.as_chunks::<4>();
    words
        .iter()
        .copied()
        .map(u32::from_le_bytes)
        .eq([address, 0, size, 0, crc32, 0])
}

#[repr(C)]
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
