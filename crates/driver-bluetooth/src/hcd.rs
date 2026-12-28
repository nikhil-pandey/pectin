//! The /chosen/pi5-bluetooth-hcd property packed by kernel/pack.py.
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

#[cfg(test)]
mod tests;
