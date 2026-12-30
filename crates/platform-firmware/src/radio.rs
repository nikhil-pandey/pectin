//! Wi-Fi and Bluetooth share the Stage 1 word reader. Only the native caller
//! touches the mapping. Read each aligned word once, even for a partial tail.
#![forbid(unsafe_code)]

use core::mem::MaybeUninit;

/// Read a byte range using aligned little-endian words. The caller supplies
/// the mapping through the last whole word, including any Stage 1 padding.
pub fn bytes(
    mut read_word: impl FnMut(u32) -> u32,
    offset: u32,
    length: usize,
) -> impl Iterator<Item = u8> {
    let mut word = 0;
    (0..length).map(move |index| {
        let position = offset.wrapping_add(index as u32);
        if index == 0 || position & 3 == 0 {
            word = read_word(position & !3);
        }
        (word >> ((position & 3) * 8)) as u8
    })
}

pub fn copy_bytes(read_word: impl FnMut(u32) -> u32, offset: u32, dest: &mut [MaybeUninit<u8>]) {
    let source = bytes(read_word, offset, dest.len());
    for (out, byte) in dest.iter_mut().zip(source) {
        out.write(byte);
    }
}

pub fn firmware_crc32(read_word: impl FnMut(u32) -> u32, length: u32) -> u32 {
    let mut crc = u32::MAX;
    for byte in bytes(read_word, 0, length as usize) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}
