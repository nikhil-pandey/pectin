//! XR10 plane layouts, upload snapshots and extended-range destination rules.
use super::super::frame::texel;
use super::super::offline::{Gpu, Image};
use super::super::reference::unpack;
use super::super::sampling::encode_xr10;
use super::super::vectors::{Case, Counts, Input, grid};
use super::super::{entry_ffi, v3d};
use super::compare::BLACK;
use crate::drawing_ffi::Source;
use std::{println, vec, vec::Vec};

fn xr(r: f32, g: f32, b: f32) -> u32 {
    encode_xr10(r) << 20 | encode_xr10(g) << 10 | encode_xr10(b)
}

fn planes(image: &mut Image, color: &[u32], alpha: &[u8]) {
    image.surface.fmt = 8;
    image.surface.alpha_offset = 4096 * 4;
    image.surface.alpha_pitch = 64;
    image.initialize(color);
    assert_eq!(alpha.len(), 4096);
    // SAFETY: The separate alpha plane follows the 64x64 color plane
    // inside this fresh 20 KiB allocation with 64 bytes of tail padding.
    unsafe {
        image
            .base()
            .add(4096 * 4)
            .copy_from_nonoverlapping(alpha.as_ptr(), 4096)
    }
}

pub(super) fn staged<T>(data: &[T], side: u32, format: i32, normalized: bool) -> Input {
    let bpp = size_of::<T>() as u32;
    let source = Source {
        width: side,
        height: side,
        pitch: bpp * side,
        len: bpp * side * side,
        bpp,
        fmt: format,
        normalized: normalized.into(),
        cpu: data.as_ptr().cast(),
        ..Source::default()
    };
    assert_eq!(data.len(), (side * side) as usize);
    Input::new(source, data.as_ptr().cast())
}

pub(super) fn dual_input(image: &mut Image) -> [Input; 2] {
    let colors = grid(64, 64, |x, y| {
        xr(x as f32 / 63., y as f32 / 63., (x ^ y) as f32 / 63.)
    });
    let alpha = grid(64, 64, |x, y| {
        if (x + y) % 7 == 0 {
            0
        } else {
            (40 + ((x * 3 + y * 2) & 215)) as u8
        }
    });
    planes(image, &colors, &alpha);
    let base = image.base();
    let mut mapped = Input::image(image, 8, false, false);
    mapped.texture.alpha = base.wrapping_add(4096 * 4);
    let staged = Input::new(
        Source {
            width: 64,
            height: 64,
            pitch: 256,
            len: 4096 * 4,
            bpp: 4,
            fmt: 8,
            linear: 1,
            cpu: base,
            alpha_cpu: mapped.texture.alpha,
            alpha_pitch: 64,
            ..Source::default()
        },
        base,
    );
    [mapped, staged]
}

pub(super) fn dark_words() -> Vec<u32> {
    grid(64, 64, |x, y| match (x + y) % 5 {
        0 => 0,
        1 => (386 << 20) | (386 << 10) | 386,
        _ => xr(x as f32 / 63., y as f32 / 63., 0.6),
    })
}

pub(super) fn high_bytes() -> Vec<[u16; 4]> {
    grid(64, 64, |x, y| {
        [
            ((x as u16 * 4) << 8) | 0x7f,
            ((y as u16 * 4) << 8) | 0x33,
            ((x + y) as u16 * 2) << 8,
            0xc855,
        ]
    })
}

pub(super) fn summed_area() -> Vec<[f32; 4]> {
    let mut sum = vec![[0.; 4]; 65 * 65];
    for y in 0..64 {
        let mut run = [0.; 4];
        for x in 0..64 {
            let rgba = unpack(texel(x, y), 0);
            for c in 0..4 {
                run[c] += rgba[c];
                sum[(y + 1) * 65 + x + 1][c] = sum[y * 65 + x + 1][c] + run[c];
            }
        }
    }
    sum
}

pub(super) fn snapshot(
    gpu: &Gpu,
    counts: &mut Counts,
    dst: &Source,
    expected: &mut [u32],
    pixels: &mut [u32],
) -> Vec<(&'static str, [usize; 4])> {
    use super::super::vectors;
    let data = pixels.as_mut_ptr();
    let texture = Input::new(
        Source {
            width: 2048,
            height: 1408,
            pitch: 2048 * 4,
            len: 2048 * 1408 * 4,
            bpp: 4,
            normalized: 1,
            linear: 1,
            cpu: data.cast(),
            ..Source::default()
        },
        data.cast(),
    );
    let cases = vectors::cache([&texture]);
    let mut before = 0;
    for (index, case) in cases.iter().enumerate() {
        if index == 2 {
            if gpu.connection.is_none() {
                before = gpu.count();
            }
            // Change a region between the old sparse fingerprint samples.
            // The preceding draw must preserve its previous upload.
            for y in 704..726 {
                for x in 1024..1056 {
                    // SAFETY: The 2048x1408 array is uniquely borrowed and
                    // staging has returned before this CPU edit.
                    unsafe {
                        *data.add(y * 2048 + x) ^= 0x00402010;
                    }
                }
            }
        }
        counts.draw(case, gpu, dst, false);
        case.model(expected, 256, 0);
        if index == 0 {
            entry_ffi::flush_shared();
        }
    }
    if gpu.connection.is_none() {
        // SAFETY: No offline callback runs concurrently with the snapshot.
        let current = unsafe { v3d::window::current_texture(gpu.log(), pixels) };
        let submissions = gpu.count().wrapping_sub(before);
        if !current || submissions != 1 {
            println!(
                "FAIL sparse texture edit (snapshot {} prior submissions {submissions})",
                i32::from(current)
            );
            counts.failed = true;
        }
    }
    cases.iter().map(|case| (case.label, case.rect())).collect()
}

pub(super) fn output(
    gpu: &Gpu,
    counts: &mut Counts,
    image: &mut Image,
    cases: &[Case<'_>],
    dual: bool,
) -> Vec<u32> {
    let mut expected = grid(64, 64, |x, y| {
        if (dual && (x + y) & 15 == 0) || (!dual && (x + y) & 7 <= 1) {
            0
        } else {
            u32::from_le_bytes([
                if dual { 100 } else { 120 },
                (y * 4) as u8,
                (x * 4) as u8,
                if dual { 180 } else { 255 },
            ])
        }
    });
    let words = grid(64, 64, |x, y| {
        let [b, g, r, a] = expected[y * 64 + x].to_le_bytes();
        if a != 0 {
            xr(
                f32::from(r) / 255.,
                f32::from(g) / 255.,
                f32::from(b) / 255.,
            )
        } else if dual || (x + y) & 7 == 1 {
            BLACK
        } else {
            0
        }
    });
    if dual {
        let alpha: Vec<_> = expected.iter().map(|word| (word >> 24) as u8).collect();
        planes(image, &words, &alpha);
    } else {
        image.surface.fmt = 9;
        image.initialize(&words);
    }
    for case in cases {
        counts.draw(case, gpu, &image.surface, dual);
        case.model(&mut expected, 64, 0);
        for pixel in &mut expected {
            let [b, g, r, a] = pixel.to_le_bytes();
            if a == 0 || (!dual && r.max(g).max(b) < 4) {
                *pixel = 0;
            } else if !dual {
                *pixel |= 0xff000000;
            }
        }
    }
    expected
}
