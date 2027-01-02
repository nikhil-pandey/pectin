//! Mesa 26.3.2 src/broadcom/cle/v3d_packet.xml and v3dvx_device.c.
//! Copyright © 2014–2017 Broadcom, © 2019–2021 Raspberry Pi Ltd.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
//!
//! The original comparison uses Mesa's generated packers. Supply their
//! unpacked inputs here, including explicit addresses in place of BO tokens.

use core::mem::{align_of, offset_of, size_of};

#[repr(C)]
#[derive(Default)]
struct Texture {
    pad: u32,
    cr: u32,
    cb: u32,
    chroma_y: u32,
    chroma_x: u32,
    disable_xor: bool,
    uif: bool,
    xor: bool,
    ub_pad: u32,
    base_level: u32,
    max_level: u32,
    swizzle_abgr: [u32; 4],
    extended: bool,
    texture_type: u32,
    depth: u32,
    height: u32,
    width: u32,
    array_stride: u32,
    swap: bool,
    address: u32,
    reverse: bool,
    transfer: u32,
    flip_y: bool,
    flip_x: bool,
}

#[repr(C)]
#[derive(Default)]
struct Sampler {
    border_color: [u32; 4],
    max_aniso: u32,
    border_mode: u32,
    wrap_i: bool,
    wrap_r: u32,
    wrap_t: u32,
    wrap_s: u32,
    bias: f32,
    max_lod: f32,
    min_lod: f32,
    srgb_disable: bool,
    depth_compare: u32,
    anisotropy: bool,
    nearest_mip: bool,
    nearest_min: bool,
    nearest_mag: bool,
}

// These match the generated record checks in tests/graphics/job_packets.c.
const _: () = {
    assert!(size_of::<Texture>() == 96 && align_of::<Texture>() == 4);
    assert!(offset_of!(Texture, ub_pad) == 24 && offset_of!(Texture, swizzle_abgr) == 36);
    assert!(offset_of!(Texture, texture_type) == 56 && offset_of!(Texture, address) == 80);
    assert!(offset_of!(Texture, transfer) == 88);
    assert!(size_of::<Sampler>() == 64 && align_of::<Sampler>() == 4);
    assert!(offset_of!(Sampler, wrap_r) == 28 && offset_of!(Sampler, min_lod) == 48);
    assert!(offset_of!(Sampler, anisotropy) == 60);
};

// SAFETY: The adapter checks both packet lengths and accepts one immutable
// generated record and one exclusive byte array per synchronous call.
unsafe extern "C" {
    fn pectin_mesa_TEXTURE_SHADER_STATE(out: &mut [u8; 24], fields: &Texture);
    fn pectin_mesa_SAMPLER_STATE(out: &mut [u8; 24], fields: &Sampler);
}

// Texture_Data_Formats from the original CSD switch, indexed by mf_format.
// The two ASTC ranges use the same 14 block geometries.
const TYPES: [u32; 69] = [
    4, 4, 109, 18, 97, 23, 24, 21, 17, 16, 31, 30, 29, 0, 2, 9, 4, 4, 4, 4, 9, 4, 19, 6, 7, 8, 115,
    4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 4, 1, 3, 5, 48, 48, 49, 49, 50,
    50, 20, 32, 32, 33, 33, 38, 38, 34, 35, 36, 37,
];

pub(super) fn states(output: &mut [u8; 64], format: u32, mode: u32, slot: u32) {
    let uif = matches!(mode, 1 | 2);
    let texture = Texture {
        cr: 0xe234_0080 >> 6,
        cb: 0xe234_0080 >> 6,
        chroma_y: 1,
        chroma_x: 1,
        uif,
        xor: mode == 2,
        // The CSD reference also borrowed the driver's UIF padding helper.
        // The image layout workload checks the padding separately.
        ub_pad: if uif {
            crate::job::uif_pad(517, format)
        } else {
            0
        },
        max_level: if mode != 0 && (slot < 4 || !slot.is_multiple_of(3)) {
            8
        } else {
            0
        },
        swizzle_abgr: if slot & 2 != 0 {
            [2, 4, 3, 5]
        } else if matches!(format, 5..=7) {
            [1, 0, 0, 2]
        } else {
            [5, 4, 3, 2]
        },
        extended: uif,
        texture_type: if format < 69 {
            TYPES[format as usize]
        } else {
            64 + (format - 69) % 14
        },
        depth: 1,
        height: 517,
        width: 869,
        swap: matches!(format, 0 | 17 | 20 | 26),
        address: 0xe234_0080,
        transfer: u32::from(matches!(
            format,
            16 | 17 | 53 | 55 | 57 | 60 | 62 | 64 | 83..
        )),
        ..Texture::default()
    };
    let sampler = if slot < 4 {
        Sampler {
            wrap_r: 1,
            wrap_t: slot >> 1,
            wrap_s: slot >> 1,
            max_lod: 15.0,
            nearest_mip: true,
            nearest_min: slot & 1 == 0,
            nearest_mag: slot & 1 == 0,
            ..Sampler::default()
        }
    } else {
        Sampler {
            max_aniso: match slot {
                4..=6 => 0,
                7..=8 => 1,
                9..=12 => 2,
                _ => 3,
            },
            border_mode: slot % 3,
            wrap_r: 1,
            wrap_t: (slot + 1) % 4,
            wrap_s: slot % 4,
            max_lod: (3584 - slot) as f32 / 256.0,
            min_lod: (128 + slot) as f32 / 256.0,
            anisotropy: slot >= 6,
            nearest_mip: slot % 3 != 2,
            nearest_min: slot & 1 == 0,
            nearest_mag: slot & 2 == 0,
            ..Sampler::default()
        }
    };
    // SAFETY: Each disjoint destination covers the checked 24 bytes, and
    // the records and their value-only fields live through the native pack.
    unsafe {
        pectin_mesa_TEXTURE_SHADER_STATE((&mut output[..24]).try_into().unwrap(), &texture);
        pectin_mesa_SAMPLER_STATE((&mut output[32..56]).try_into().unwrap(), &sampler);
    }
}
