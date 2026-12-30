//! SDIO, radio firmware, channel and Skywalk queue workloads from tests/wifi.
use crate::apple::wide_channel_flag;
use crate::sdio::extended;
use crate::skywalk::{CATEGORIES, Cursor, SLOTS, select};
use core::mem::MaybeUninit;
use pectin_platform_firmware::radio::{copy_bytes, firmware_crc32};

// CMD53 cases from test_wifi_sdio.cpp. Decode fields independently of the encoder.
#[test]
fn extended_command_fields() {
    const READ: bool = false;
    const WRITE: bool = true;
    const FIXED: bool = false;
    const INCREMENT: bool = true;
    const BYTES: bool = false;
    const BLOCKS: bool = true;
    const MAX_ADDRESS: u32 = 0x1ffff;

    assert_eq!(
        extended(READ, 1, 0x8000, INCREMENT, BYTES, 4, 0),
        Some(0x1500_0004)
    );
    assert_eq!(
        extended(WRITE, 2, 0x8000, FIXED, BLOCKS, 2, 512),
        Some(0xa900_0002)
    );
    assert_eq!(
        extended(READ, 2, 0, FIXED, BYTES, 512, 0),
        Some(0x2000_0000)
    );
    assert!(extended(READ, 1, MAX_ADDRESS, INCREMENT, BYTES, 1, 0).is_some());
    assert!(extended(READ, 1, MAX_ADDRESS, INCREMENT, BYTES, 2, 0).is_none());
    assert!(extended(READ, 1, MAX_ADDRESS, FIXED, BLOCKS, 511, 512).is_some());
    assert!(extended(READ, 1, 0, FIXED, BLOCKS, 512, 512).is_none());
    assert!(extended(READ, 1, 0, FIXED, BYTES, 0, 0).is_none());
    assert!(extended(READ, 1, 0, FIXED, BLOCKS, 1, 0).is_none());
    assert!(extended(READ, 1, 0, FIXED, BLOCKS, 1, 2049).is_none());
    assert!(extended(READ, 9, 0, FIXED, BYTES, 2, 0).is_none());

    for function in 0..=7 {
        for count in 1..=512 {
            for increment in [FIXED, INCREMENT] {
                let address = (function << 10) | count;
                let arg = extended(WRITE, function, address, increment, BYTES, count, 0).unwrap();
                assert_eq!(arg >> 31, 1);
                assert_eq!((arg >> 28) & 7, function);
                assert_eq!((arg >> 27) & 1, 0);
                assert_eq!((arg >> 26) & 1, u32::from(increment));
                assert_eq!((arg >> 9) & MAX_ADDRESS, address);
                assert_eq!(arg & 511, count % 512);
            }
        }
    }
}

#[test]
fn wide_channel_flags() {
    // kChannelExtensionAbove and kChannel40Mhz from wifi_native_channels.hpp.
    assert_eq!(wide_channel_flag(0xd826), 0x200);
    assert_eq!(wide_channel_flag(0xd926), 0x04);
    assert_eq!(wide_channel_flag(0xd068), 0);
}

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

// test_wifi_native_skywalk.cpp uses packet addresses. The corresponding
// (category, slot) pairs identify the same packets without native storage.
#[test]
fn transmit_order() {
    const BEST_EFFORT: usize = 0;
    const BACKGROUND: usize = 1;
    const VIDEO: usize = 2;
    const VOICE: usize = 3;
    let mut rings = [Cursor::default(); CATEGORIES];
    assert_eq!(select(&rings, false, 0), None);
    assert_eq!(select(&rings, true, 0), None);
    for category in [BACKGROUND, BEST_EFFORT, VIDEO, VOICE, VOICE] {
        rings[category].push().unwrap();
    }
    let expected = [
        (VOICE, 0),
        (VOICE, 1),
        (VIDEO, 0),
        (BEST_EFFORT, 0),
        (BACKGROUND, 0),
    ];
    for (category, slot) in expected {
        assert_eq!(select(&rings, true, 0), Some(category));
        assert_eq!(rings[category].pop(), Some(slot));
    }
    assert_eq!(select(&rings, false, 0), None);

    let voice = rings[VOICE].push().unwrap();
    let normal = rings[BEST_EFFORT].push().unwrap();
    let voice_blocked = 1 << VOICE;
    assert_eq!(select(&rings, true, voice_blocked), Some(BEST_EFFORT));
    assert_eq!(rings[BEST_EFFORT].pop(), Some(normal));
    assert_eq!(select(&rings, true, voice_blocked), None);
    assert!(select(&rings, false, 0).is_some());
    assert_eq!(select(&rings, true, 0), Some(VOICE));
    assert_eq!(rings[VOICE].front(), Some(voice));

    let mut accepted = 0;
    while rings[BACKGROUND].push().is_some() {
        accepted += 1;
    }
    assert_eq!(accepted, SLOTS - 1);
    assert!(rings[VIDEO].push().is_some());
}
