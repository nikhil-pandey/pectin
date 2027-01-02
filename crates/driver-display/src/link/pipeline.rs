// SPDX-License-Identifier: MIT
//! Pixel timing, valve and RGB configuration from drivers/display/{pixel_pipeline,
//! rgb_identity,core_positions}.hpp at 852edf0a. Retains Cam396's Project Malum credit.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use super::Raster;

// The caller holds the HDMI lock. Mappings remain stable until completion.
pub trait Region {
    const BYTES: u32;

    fn valid(&self) -> bool;
    fn read(&self, offset: u32) -> Option<u32>;
    fn write(&self, offset: u32, value: u32);

    // Borrow even short coefficient blocks. A by-value copy can pull in
    // the compiler's memcpy, which uses XNU's reserved x18 on ARM64.
    fn store<const START: u32, const N: usize>(&self, words: &[u32; N]) {
        const {
            assert!(START.is_multiple_of(4) && START < Self::BYTES);
            assert!(N <= ((Self::BYTES - START) / 4) as usize);
        }
        for (i, &word) in words.iter().enumerate() {
            self.write(START + 4 * i as u32, word);
        }
    }

    fn replace<const OFFSET: u32, const MASK: u32>(&self, bits: u32) -> bool {
        const {
            assert!(MASK != 0 && OFFSET.is_multiple_of(4) && OFFSET <= Self::BYTES - 4);
        }
        self.replace_word(OFFSET, MASK, bits)
    }

    fn replace_word(&self, offset: u32, mask: u32, bits: u32) -> bool {
        if !offset.is_multiple_of(4) || offset >= Self::BYTES || mask == 0 || bits & !mask != 0 {
            return false;
        }
        let Some(word) = self.read(offset) else {
            return false;
        };
        self.write(offset, (word & !mask) | bits);
        true
    }
}

fn core(hdmi: &impl Region, dvp: &impl Region, image: &Raster, ten_bits: bool) -> bool {
    const MANUAL_FORMAT: u32 = (1 << 15) | (1 << 5); // Ignore vsync predictions.
    if !hdmi.valid() || !dvp.valid() || !hdmi.replace::<0xe8, MANUAL_FORMAT>(MANUAL_FORMAT) {
        return false;
    }

    hdmi.store::<0xec, _>(&[image.x1, image.x2, image.y1]);
    hdmi.store::<0x100, _>(&[image.y1]);
    hdmi.store::<0xf8, _>(&[image.y2]);
    hdmi.store::<0x104, _>(&[image.y2alt]);

    // Both the packer and its announcing packet use the same color depth.
    let depth = if ten_bits { 5 } else { 0 };
    if !hdmi.replace::<0x18c, 0x70f>(0x200 | depth)
        || !hdmi.replace::<0x198, 0xffff>(0x10 | depth << 8)
        || !hdmi.replace::<0x194, 0x8000_0000>(0x8000_0000)
        || !hdmi.replace::<0x114, 0xf>(0)
    {
        return false;
    }
    dvp.store::<0xbc, _>(&[0]);
    true
}

fn valve(pv: &impl Region, counts: [u32; 4]) -> bool {
    // Sample control again after disabling the valve.
    if !pv.valid() || !pv.replace::<0, 1>(0) || !pv.replace::<0, 2>(2) {
        return false;
    }
    pv.store::<0x0c, _>(&[counts[0], counts[1]]);
    pv.store::<0x04, _>(&[0x2000_0002, 0]);
    pv.store::<0x14, _>(&[counts[2], counts[3]]);
    pv.store::<0x34, _>(&[0x20]);
    pv.store::<0x94, _>(&[0x111]);
    const CONFIGURED: u32 = 0x17_7002;
    pv.store::<0, _>(&[CONFIGURED]);
    pv.store::<0, _>(&[CONFIGURED | 1]);
    true
}

fn colour(csc: &impl Region, dvp: &impl Region, hdmi: &impl Region) -> bool {
    if !csc.valid() || !dvp.valid() || !hdmi.valid() {
        return false;
    }
    // Row-major [R, G, B, 1] coefficients, first cell in the low half.
    const UNITY: u32 = 1 << 13;
    csc.store::<0x04, _>(&[UNITY, 0, UNITY << 16, 0, 0, UNITY]);
    dvp.store::<0xf0, _>(&[0, 0x35_4021]);
    csc.store::<0x2c, _>(&[0]);
    csc.store::<0, _>(&[7]);
    hdmi.store::<0x7c, _>(&[1]); // FIFO master.
    true
}

pub fn program(
    hdmi: &impl Region,
    dvp: &impl Region,
    pv: &impl Region,
    csc: &impl Region,
    image: &Raster,
    ten_bits: bool,
) -> bool {
    core(hdmi, dvp, image, ten_bits) && valve(pv, image.counts) && colour(csc, dvp, hdmi)
}
