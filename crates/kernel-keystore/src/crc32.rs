//! IEEE CRC32 for GPT headers, partition tables, metadata and images.
#![forbid(unsafe_code)]

pub fn crc32_update(crc: u32, bytes: &[u8]) -> u32 {
    let mut crc = !crc;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

pub fn crc32(bytes: &[u8]) -> u32 {
    crc32_update(0, bytes)
}
