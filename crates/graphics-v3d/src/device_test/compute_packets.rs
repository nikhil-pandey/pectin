//! Mesa 26.3.2 src/broadcom/cle/v3d_packet.xml and v3dvx_device.c.
//! Copyright © 2014–2017 Broadcom, © 2019–2021 Raspberry Pi Ltd.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
//!
//! The original comparison uses Mesa's generated packers. Supply their
//! unpacked inputs here, including explicit addresses in place of BO tokens.

use crate::mesa_packets::{SamplerState, TextureShaderState};

// Texture_Data_Formats from the original CSD switch, indexed by mf_format.
// The two ASTC ranges use the same 14 block geometries.
const TYPES: [u32; 69] = [
    4, 4, 109, 18, 97, 23, 24, 21, 17, 16, 31, 30, 29, 0, 2, 9, 4, 4, 4, 4, 9, 4, 19, 6, 7, 8, 115,
    4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 1, 3, 5, 48, 48, 49, 49, 50,
    50, 20, 32, 32, 33, 33, 38, 38, 34, 35, 36, 37,
];

pub(super) fn states(output: &mut [u8; 64], format: u32, mode: u32, slot: u32) {
    let uif = matches!(mode, 1 | 2);
    let [swizzle_a, swizzle_b, swizzle_g, swizzle_r] = if slot & 2 != 0 {
        [2, 4, 3, 5]
    } else if matches!(format, 5..=7) {
        [1, 0, 0, 2]
    } else {
        [5, 4, 3, 2]
    };
    let texture = TextureShaderState {
        texture_base_pointer_cr: 0xe234_0080 >> 6,
        texture_base_pointer_cb: 0xe234_0080 >> 6,
        chroma_offset_y: 1,
        chroma_offset_x: 1,
        level_0_is_strictly_uif: uif,
        level_0_xor_enable: mode == 2,
        // The CSD reference also borrowed the driver's UIF padding helper.
        // The image layout workload checks the padding separately.
        level_0_ub_pad: if uif {
            crate::job::uif_pad(517, format)
        } else {
            0
        },
        max_level: if mode != 0 && (slot < 4 || !slot.is_multiple_of(3)) {
            8
        } else {
            0
        },
        swizzle_a,
        swizzle_b,
        swizzle_g,
        swizzle_r,
        extended: uif,
        texture_type: if format < 69 {
            TYPES[format as usize]
        } else {
            64 + (format - 69) % 14
        },
        image_depth: 1,
        image_height: 517,
        image_width: 869,
        r_b_swap: matches!(format, 0 | 17 | 20 | 26),
        texture_base_pointer: 0xe234_0080,
        transfer_func: u32::from(matches!(
            format,
            16 | 17 | 53 | 55 | 57 | 60 | 62 | 64 | 83..
        )),
        ..TextureShaderState::default()
    };
    let sampler = if slot < 4 {
        SamplerState {
            wrap_r: 1,
            wrap_t: slot >> 1,
            wrap_s: slot >> 1,
            max_level_of_detail: 15.0,
            mip_filter_nearest: true,
            min_filter_nearest: slot & 1 == 0,
            mag_filter_nearest: slot & 1 == 0,
            ..SamplerState::default()
        }
    } else {
        SamplerState {
            maximum_anisotropy: match slot {
                4..=6 => 0,
                7..=8 => 1,
                9..=12 => 2,
                _ => 3,
            },
            border_color_mode: slot % 3,
            wrap_r: 1,
            wrap_t: (slot + 1) % 4,
            wrap_s: slot % 4,
            max_level_of_detail: (3584 - slot) as f32 / 256.0,
            min_level_of_detail: (128 + slot) as f32 / 256.0,
            anisotropy_enable: slot >= 6,
            mip_filter_nearest: slot % 3 != 2,
            min_filter_nearest: slot & 1 == 0,
            mag_filter_nearest: slot & 2 == 0,
            ..SamplerState::default()
        }
    };
    output[..24].copy_from_slice(&texture.pack());
    output[32..56].copy_from_slice(&sampler.pack());
}
