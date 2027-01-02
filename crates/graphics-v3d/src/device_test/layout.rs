//! Mip layout and TFU inputs from Pectin's job_parity.c and job_reference.inc
//! at 948b6424. Mesa 26.3.2 v3dv_image.c, v3dv_limits.h, v3d_tiling.c,
//! v3dvx_formats.c and v3dvx_meta_common.c.
//! Copyright © 2014–2017 Broadcom, © 2019–2021 Raspberry Pi Ltd.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::{Buffer, Offline};
use crate::abi::SubmitTfu;
use crate::job::target::half;
use crate::job_ffi::{encode_tfu, write_miptree};
use core::mem::MaybeUninit;
use pectin_graphics_layout::image::{self, Miptree};
use pectin_graphics_layout::transfer::{Surface, miptree_surface, raster_surface, uif_surface};

// SAFETY: job_packets.h exposes Mesa's inline helpers for the five supported
// bytes-per-element values from the table below.
unsafe extern "C" {
    safe static pectin_mesa_utile_width: extern "C" fn(i32) -> u32;
    safe static pectin_mesa_utile_height: extern "C" fn(i32) -> u32;
}

// Use the signed exponent and round the significand by adding just below
// half a unit plus the low retained bit. This preserves ties to even.
pub(super) fn binary16(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = (bits >> 16) as u16 & 0x8000;
    let exponent = (bits >> 23) & 255;
    let fraction = bits & 0x7fffff;
    let rounded = |value: u32, shift: u32| {
        let bias = (1 << (shift - 1)) - 1 + ((value >> shift) & 1);
        ((value + bias) >> shift) as u16
    };
    sign | match exponent {
        255 if fraction != 0 => 0x7e00,
        143.. => 0x7c00,
        113..=142 => (((exponent - 112) << 10) as u16) + rounded(fraction, 13),
        102..=112 => rounded(fraction | 0x800000, 126 - exponent),
        _ => 0,
    }
}

// The old unsigned ceiling division wraps the addition before dividing.
fn units(size: u32, unit: u32) -> u32 {
    size.wrapping_add(unit - 1) / unit
}

fn aligned(size: u32, unit: u32) -> u32 {
    units(size, unit) * unit
}

struct Format {
    id: u32,
    cpp: u32,
    block: [u32; 2],
    utile: [u32; 2],
}

impl Format {
    fn new(id: u32) -> Self {
        // Stored element sizes by native mf_format number, through EAC_RG11_SNORM.
        #[rustfmt::skip]
        const CPP: [u32; 69] = [
            4, 4, 4, 8, 1, 4, 4, 2, 4, 2,
            16, 8, 4, 1, 2, 4, 4, 4, 4, 4,
            4, 1, 4, 2, 2, 2, 2, 1, 2, 2,
            4, 4, 2, 2, 4, 8, 8, 4, 8, 8,
            16, 16, 4, 2, 4, 8, 2, 4, 8, 1,
            2, 4, 8, 8, 16, 16, 16, 16, 4, 8,
            8, 8, 8, 16, 16, 8, 8, 16, 16,
        ];
        #[rustfmt::skip]
        const ASTC: [[u32; 2]; 14] = [
            [4, 4], [5, 4], [5, 5], [6, 5], [6, 6], [8, 5], [8, 6],
            [8, 8], [10, 5], [10, 6], [10, 8], [10, 10], [12, 10], [12, 12],
        ];
        let cpp = match id {
            69..=96 => 16,
            97 => 4, // one past the format range
            _ => CPP[id as usize],
        };
        let block = match id {
            52..=57 | 59..=68 => [4, 4],
            69..=96 => ASTC[(id - 69) as usize % 14],
            _ => [1, 1],
        };
        let utile = [
            pectin_mesa_utile_width(cpp as i32),
            pectin_mesa_utile_height(cpp as i32),
        ];
        Self {
            id,
            cpp,
            block,
            utile,
        }
    }

    fn check(&self) {
        let actual = image::block(self.id);
        assert_eq!(
            [u32::from(actual.width), u32::from(actual.height)],
            self.block
        );
        assert_eq!(image::cpp(self.id), self.cpp);
        // Blend and 4x resolve use the same predicate in the backend.
        // The two references check integer and 32F targets independently.
        let integer = matches!(self.id, 2 | 4 | 18 | 19 | 27..=51 | 58);
        let blend = !integer && !matches!(self.id, 10..=12);
        let resolve = matches!(self.id, 0 | 1 | 3 | 5..=9 | 13..=17 | 20..=26 | 52..=57 | 59..);
        assert_eq!(image::blends(self.id), blend);
        assert_eq!(image::blends(self.id), resolve);
    }

    // Return pitch in blocks, padded height, native tiling and UIF pad rows.
    fn tiled(&self, width: u32, height: u32, mip: bool) -> [u32; 4] {
        let [uw, uh] = self.utile;
        let w = units(width, self.block[0]);
        let h = units(height, self.block[1]);
        if mip && (w <= uw || h <= uh) {
            return [aligned(w, uw), aligned(h, uh), 3, 0];
        }
        if mip && w <= 4 * uw {
            let (pitch, tiling) = if w <= 2 * uw {
                (2 * uw, 4)
            } else {
                (4 * uw, 5)
            };
            return [pitch, aligned(h, 2 * uh), tiling, 0];
        }
        // The cache holds 32 UIF block rows. Avoid the first and last
        // six rows around a page-cache boundary after the first page.
        let rows = units(h, 2 * uh);
        let pad = match rows % 32 {
            r @ 1..=5 if rows >= 32 => 6 - r,
            r @ 27..=31 => 32 - r,
            _ => 0,
        };
        let tiling = if (rows + pad).is_multiple_of(32) {
            2
        } else {
            1
        };
        [aligned(w, 8 * uw), (rows + pad) * 2 * uh, tiling, pad]
    }

    // The complete native record has two header words and 15 six-word
    // slices. Keep the unused slices and failed layout outputs zero.
    fn tree(&self, width: u32, height: u32, levels: u32) -> [u32; 92] {
        let mut words = [0; 92];
        if width == 0 || height == 0 || !(1..=15).contains(&levels) {
            return words;
        }
        let extent = |size: u32, block| {
            let blocks = units((size / 2).max(1), block);
            let mut power = 1;
            while power < blocks {
                power *= 2;
            }
            (2 * block).wrapping_mul(power)
        };
        let pot_w = extent(width, self.block[0]);
        let pot_h = extent(height, self.block[1]);
        let mut offset = 0u32;
        words[0] = levels;
        for i in (0..levels).rev() {
            let minify = |size: u32| (size >> i).max(1);
            let (w, h) = (minify(width), minify(height));
            let [pitch, rows, tiling, _] = if i <= 1 {
                self.tiled(w, h, true)
            } else {
                self.tiled(minify(pot_w), minify(pot_h), true)
            };
            let index = 2 + i as usize * 6;
            let stride = pitch.wrapping_mul(self.cpp);
            words[index..index + 6].copy_from_slice(&[offset, w, h, stride, rows, tiling]);
            let mut bytes = rows.wrapping_mul(stride);
            if i == 1 && pitch > 8 * self.utile[0] && rows > 52 * self.utile[1] {
                bytes = aligned(bytes, 4096);
            }
            offset = offset.wrapping_add(bytes);
        }
        let shift = words[2].wrapping_neg() & 4095;
        for start in (2..2 + 6 * levels as usize).step_by(6) {
            words[start] = words[start].wrapping_add(shift);
        }
        words[1] = offset.wrapping_add(shift);
        words
    }
}

fn check_surface(actual: &Surface, bo: *mut Buffer, expected: [u32; 8]) {
    assert_eq!(actual.bo, bo);
    assert_eq!(
        [
            actual.offset,
            actual.width,
            actual.height,
            actual.stride,
            actual.padded_height_ub,
            actual.tiling,
            actual.format,
            actual.levels,
        ],
        expected
    );
}

const _: () = {
    assert!(size_of::<SubmitTfu>() == 72 && align_of::<SubmitTfu>() == 4);
    assert!(size_of::<Miptree>() == 368 && align_of::<Miptree>() == 4);
};

/// # Safety
/// Both surfaces retain live, read-only BOs for the duration of encoding.
unsafe fn transfer(
    gpu: &Offline,
    src: &Surface,
    dst: &Surface,
    expected: Option<[u32; 18]>,
    sync: [u64; 2],
) {
    let mut words = [0x78787878u32; 18];
    // SAFETY: Both descriptors and the disjoint writable output satisfy
    // encode_tfu's contract. SubmitTfu consists of 18 aligned u32 words.
    let ok = unsafe { encode_tfu(src, dst, words.as_mut_ptr().cast()) };
    assert_eq!(ok, expected.is_some());
    assert_eq!(words, expected.unwrap_or([0x78787878; 18]));
    assert_eq!(gpu.take_sync_bytes(), sync);
}

impl Format {
    /// # Safety
    /// The surfaces must reference the live local buffers in layout().
    unsafe fn check_transfer(&self, gpu: &Offline, src: &Surface, dst: &Surface, level: u32) {
        let shared = level & 8 != 0;
        let mut words = [0; 18];
        let kind = match self.cpp {
            1 => 0,
            2 => 16,
            4 => 4,
            8 => 18,
            16 => 31,
            _ => unreachable!(),
        };
        words[0] = kind << 16;
        words[1] = if shared { 0x70140 } else { 0x32140 };
        words[2] = src.stride / self.cpp;
        words[5] = 0x70000u32.wrapping_add(dst.offset);
        words[6] = units(dst.height, self.block[1]) << 16 | units(dst.width, self.block[0]);
        words[11] = ([0, 6, 7, 3, 4, 5][dst.tiling as usize] << 12) | (dst.padded_height_ub << 16);
        words[12] = 17;
        words[13] = if shared { 0 } else { 81 };
        let mut sync = [0; 2];
        for (phase, skip) in [level & 2 != 0, level & 6 != 0].into_iter().enumerate() {
            words[16 + phase] = u32::from(skip);
            sync[usize::from(skip)] += 8192;
        }
        if !shared {
            words[16] |= (level & 1) << 1;
            words[17] |= 2;
            sync[(level & 1) as usize] += 4096;
            sync[1] += 4096;
        }
        // SAFETY: The caller retains both referenced buffer records.
        unsafe { transfer(gpu, src, dst, Some(words), sync) };
    }

    fn layout(&self, gpu: &Offline, width: u32, height: u32, levels: u32) {
        let mut a = Buffer {
            handle: 81,
            offset: 0x32000,
            size: 4096,
            client_mapped: true,
            ..Buffer::default()
        };
        let mut b = Buffer {
            handle: 17,
            offset: 0x70000,
            size: 8192,
            ..Buffer::default()
        };
        b.map = (&raw mut b).cast();
        let stride = width.wrapping_mul(self.cpp);
        let mut src = raster_surface(&raw mut a, 0x140, width, height, stride, self.id);
        check_surface(
            &src,
            &raw mut a,
            [0x140, width, height, stride, 0, 0, self.id, 0],
        );

        let [pitch, rows, tiling, pad] = self.tiled(width, height, false);
        let pitch = pitch.wrapping_mul(self.cpp);
        assert_eq!(
            image::uif_size(width, height, self.id),
            pitch.wrapping_mul(rows)
        );
        let [rgba_pitch, rgba_rows, ..] = Format::new(1).tiled(width, height, false);
        assert_eq!(
            image::uif_size(width, height, 1),
            rgba_pitch.wrapping_mul(4).wrapping_mul(rgba_rows)
        );
        let dst = uif_surface(&raw mut b, 0x40, width, height, self.id);
        check_surface(
            &dst,
            &raw mut b,
            [
                0x40,
                width,
                height,
                pitch,
                rows / (2 * self.utile[1]),
                tiling,
                self.id,
                0,
            ],
        );
        assert_eq!(image::uif_pad(height, self.id), pad);
        // SAFETY: Both BOs are live, and their map values are only inspected for null.
        unsafe { self.check_transfer(gpu, &src, &dst, 0) };

        let expected = self.tree(width, height, levels);
        let mut words = [0xacacacacu32; 92];
        // SAFETY: The 92 aligned words have the exact Miptree size. Its
        // fields are all u32 and cover the entire record without padding.
        let output = unsafe { &mut *words.as_mut_ptr().cast::<MaybeUninit<Miptree>>() };
        let valid = write_miptree(output, width, height, self.id, levels);
        assert_eq!(valid, expected[0] != 0);
        assert_eq!(
            words, expected,
            "format {}, {width}x{height}, {levels} levels",
            self.id
        );
        if !valid {
            return;
        }
        // SAFETY: The complete initialized representation was checked above.
        let tree = unsafe { &*words.as_ptr().cast::<Miptree>() };
        for i in 0..levels {
            let idx = 2 + 6 * i as usize;
            let [base, w, h, stride, rows, tiling]: [u32; 6] =
                expected[idx..idx + 6].try_into().unwrap();
            let ub = if tiling <= 2 {
                rows / (2 * self.utile[1])
            } else {
                0
            };
            a.no_sync = i & 1 != 0;
            b.no_sync = i & 2 != 0;
            b.no_post_sync = i & 4 != 0;
            let dst = miptree_surface(tree, &raw mut b, 0x1000, i, self.id).unwrap();
            check_surface(
                &dst,
                &raw mut b,
                [
                    base.wrapping_add(0x1000),
                    w,
                    h,
                    stride,
                    ub,
                    tiling,
                    self.id,
                    if i == 0 { levels } else { 1 },
                ],
            );
            src.width = dst.width;
            src.height = dst.height;
            src.bo = if i & 8 != 0 { &raw mut b } else { &raw mut a };
            // SAFETY: Both BO records are stationary through this call.
            unsafe { self.check_transfer(gpu, &src, &dst, i) };
        }
    }
}

fn refusals(gpu: &Offline) {
    let mut a = Buffer {
        handle: 17,
        size: u32::MAX,
        client_mapped: true,
        ..Buffer::default()
    };
    let mut b = Buffer {
        handle: 18,
        client_mapped: true,
        ..Buffer::default()
    };
    let mut src = raster_surface(&raw mut a, 0, 640, 480, 2560, 1);
    let mut dst = uif_surface(&raw mut b, 0, 640, 480, 2);
    let mut expected = [0; 18];
    expected[0] = 4 << 16;
    expected[2] = 640;
    expected[6] = (480 << 16) | 640;
    // 60 UIF rows round up to 64 at the second cache boundary.
    expected[11] = (64 << 16) | (7 << 12);
    expected[12] = 18;
    expected[13] = 17;
    expected[17] = 2;
    // SAFETY: Both surfaces retain live local buffers through all six calls.
    unsafe {
        transfer(gpu, &src, &dst, Some(expected), [0; 2]);
        transfer(gpu, &dst, &src, None, [0; 2]);
        transfer(gpu, &src, &src, None, [0; 2]);
        dst.width += 1;
        transfer(gpu, &src, &dst, None, [0; 2]);
        dst.width -= 1;
        src.stride += 1;
        transfer(gpu, &src, &dst, None, [0; 2]);
        src.stride -= 1;
        dst.format = 3;
        transfer(gpu, &src, &dst, None, [0; 2]);
    }
}

pub(super) fn run(gpu: &Offline) {
    for high in 0..512 {
        for low in [0, 1, 0xfff, 0x1000, 0x1001, 0x3000, 0x7ff000, 0x7fffff] {
            let value = f32::from_bits((high << 23) | low);
            assert_eq!(half(value), binary16(value));
        }
    }
    let sizes = [
        0,
        1,
        2,
        4,
        7,
        8,
        15,
        16,
        17,
        31,
        32,
        33,
        64,
        65,
        129,
        208,
        209,
        248,
        256,
        257,
        512,
        1080,
        1920,
        3840,
        16384,
        u32::MAX,
    ];
    for id in 0..=97 {
        let format = Format::new(id);
        format.check();
        for (i, &width) in sizes.iter().enumerate() {
            for (j, &height) in sizes.iter().enumerate() {
                format.layout(gpu, width, height, ((i + j) % 17) as u32);
            }
        }
    }
    refusals(gpu);
}
