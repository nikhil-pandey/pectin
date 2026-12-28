//! Radio firmware reader cases from tests/wifi/test_wifi_sdio.cpp.
use crate::radio::{copy_bytes, firmware_crc32};
use core::mem::MaybeUninit;

fn load_le32(bytes: &[u8], offset: u32) -> u32 {
    u32::from_le_bytes(*bytes[offset as usize..].first_chunk().unwrap())
}

#[test]
fn firmware_checksum() {
    let payload = b"123456789\xfd\xfe\xff";
    let read = |offset| load_le32(payload, offset);
    assert_eq!(firmware_crc32(read, 9), 0xcbf4_3926);
    assert_eq!(firmware_crc32(read, 8), 0x9ae0_daaf);
    assert_eq!(firmware_crc32(read, 0), 0);
}

#[test]
#[allow(
    unsafe_code,
    reason = "The native copy destination permits uninitialized byte slots"
)]
fn bluetooth_handoff_copy() {
    let original = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
    let read = |offset: u32| {
        assert!(offset & 3 == 0 && (offset as usize) < original.len());
        load_le32(&original, offset)
    };
    for offset in 0..original.len() {
        for size in 0..=original.len() - offset {
            let mut copy = [MaybeUninit::new(0); 12];
            copy_bytes(read, offset as u32, &mut copy[..size]);
            // SAFETY: Every slot starts initialized and copy_bytes only writes bytes.
            let copied = unsafe { copy[..size].assume_init_ref() };
            assert_eq!(copied, &original[offset..offset + size]);
        }
    }
}
