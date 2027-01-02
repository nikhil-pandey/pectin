// SPDX-License-Identifier: MIT
//! Shared transmitter settings from drivers/display/{hdmi_clock_bcm2712,
//! core_positions}.hpp at 0186cf06. Retains Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

// The display programs the PHY and rate manager. Audio decodes a snapshot
// of those same words to calculate packet capacity and clock recovery.
pub mod clock {
    pub const PHY_REFERENCE: u32 = 0x2036;
    pub const PHY_POST: u32 = 9;
    pub const REFERENCE_HZ: u64 = 54_000_000;
    pub const SCALE: u64 = 1 << 22;
    pub const COUNT_TAG: u32 = 1 << 31;
    pub const COUNT_MASK: u32 = COUNT_TAG - 1;
    pub const DIVIDER_TAG: u32 = 1 << 10;
    pub const DIVIDER_MASK: u32 = DIVIDER_TAG - 1;
    pub const STRIDE: u64 = 5;
    pub const LOWER_HZ: u64 = 4_000_000_000;
    pub const UPPER_HZ: u64 = 6_000_000_000;
    pub const MIN_PIXEL_HZ: u32 = 25_000_000;
    pub const MAX_PIXEL_HZ: u32 = 600_000_000;

    const _: () = {
        assert!(PHY_REFERENCE == 0x2036 && PHY_POST == 9);
        assert!(REFERENCE_HZ == 54_000_000 && SCALE == 1 << 22);
        assert!(COUNT_MASK == 0x7fff_ffff && COUNT_TAG == 1 << 31);
        assert!(DIVIDER_MASK == 0x3ff && DIVIDER_TAG == 1 << 10);
        assert!(STRIDE == 5 && LOWER_HZ == 4_000_000_000 && UPPER_HZ == 6_000_000_000);
        assert!(MIN_PIXEL_HZ == 25_000_000 && MAX_PIXEL_HZ == 600_000_000);
    };
}

pub const MODE_ACTIVE: u32 = 1 << 1;

// Packet RAM groups and their enable bits are independent fields.
pub mod packet {
    pub const WORDS: usize = 9;
    pub type Image = [u32; WORDS];
    const GROUP_BYTES: u32 = size_of::<Image>() as u32;
    const CONFIG_MASK: u32 = 0x0001_3fff;
    const STATUS_MASK: u32 = 0x0000_3fff;
    pub const ENABLE: u32 = CONFIG_MASK & !STATUS_MASK;

    const fn offset(group: u32) -> u32 {
        assert!(group < 14);
        group * GROUP_BYTES
    }

    const fn mask(bit: u32) -> u32 {
        assert!(bit < 14);
        1 << bit
    }

    pub const AVI_OFFSET: u32 = offset(2);
    pub const AVI_MASK: u32 = mask(2);
    pub const AUDIO_OFFSET: u32 = offset(4);
    pub const AUDIO_MASK: u32 = mask(4);
    pub const HDR_OFFSET: u32 = offset(7);
    pub const HDR_MASK: u32 = mask(7);

    const _: () = {
        assert!(super::MODE_ACTIVE == 1 << 1 && ENABLE == 1 << 16);
        assert!(size_of::<u32>() == 4 && WORDS == 9 && GROUP_BYTES == 36);
        assert!(AVI_MASK == 4 && AVI_OFFSET == 2 * 36);
        assert!(AUDIO_MASK == 1 << 4 && AUDIO_OFFSET == 0x90);
        assert!(HDR_MASK == 128 && HDR_OFFSET == 7 * 36);
    };
}
