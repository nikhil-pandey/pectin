//! Inputs and independent expected colors from tests/pi/fixed.c at 542aa2db.
#![forbid(unsafe_code)]
use super::{HALF, MASK, MESH_LIT, PIXELS, SIDE, SOLID, XR};
use core::mem::MaybeUninit;
use std::eprintln;

// Every nonzero component is an exact multiple of 1/64 through 1.0. Its
// binary32 exponent fits binary16 and the discarded fraction bits are zero.
fn half(step: usize) -> u16 {
    if step == 0 {
        return 0;
    }
    let value = step as f32 / SIDE as f32;
    ((value.to_bits() >> 13) - ((127 - 15) << 10)) as u16
}

pub(super) fn prepare(
    pipe: i32,
    source: &mut [MaybeUninit<u8>; PIXELS * 8],
    mask: &mut [MaybeUninit<u8>; PIXELS],
) {
    for (i, alpha) in mask.iter_mut().enumerate() {
        let (x, y) = (i % SIDE, i / SIDE);
        let coverage = ((x ^ y) * 4 + 3) as u8;
        alpha.write(coverage);
        let value = if pipe == XR {
            ((384 + 8 * x) << 20) | ((384 + 8 * y) << 10) | 639
        } else {
            0xff00_0000 | ((4 * x) << 16) | ((4 * y) << 8) | 127
        };
        source[4 * i..4 * i + 4].write_copy_of_slice(&(value as u32).to_le_bytes());
        if pipe == MASK {
            source[i].write(coverage);
        }
    }
    if pipe == HALF {
        for (i, pixel) in source.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            let channels = [half(i % SIDE), half(i / SIDE), half(SIDE / 4), half(SIDE)];
            for (bytes, value) in pixel.as_chunks_mut::<2>().0.iter_mut().zip(channels) {
                bytes.write_copy_of_slice(&value.to_le_bytes());
            }
        }
    }
}

fn srgb(x: f32) -> f32 {
    255.0
        * if x < 0.0031308 {
            12.92 * x
        } else {
            1.055 * x.powf(1.0 / 2.4) - 0.055
        }
}

pub(super) fn check(pipe: i32, bytes: &[u8; PIXELS * 4]) -> bool {
    for (i, pixel) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (i % SIDE, i / SIDE);
        let a = ((x ^ y) * 4 + 3) as f32;
        let green = (3 * y) as f32;
        let red = (4 * x) as f32;
        let expected = match pipe {
            SOLID | MESH_LIT => [127.5, 191.25, 255.0, 255.0],
            XR => [63.75, green, red, a],
            HALF => [
                srgb(0.25) * 0.5,
                srgb(y as f32 / SIDE as f32) * 0.75,
                srgb(x as f32 / SIDE as f32),
                255.0,
            ],
            MASK => [a * 0.5, a * 0.75, a, a],
            _ => [63.5, green, red, 255.0],
        };
        for (channel, (&got, want)) in pixel.iter().zip(expected).enumerate() {
            if (f32::from(got) - want).abs() > 1.0 {
                eprintln!(
                    "pipeline {pipe} ({x},{y}) channel {channel} got {got} expected {want:.2}"
                );
                return false;
            }
        }
    }
    true
}

pub(super) fn partial(bytes: &[u8; PIXELS * 4]) -> bool {
    for (i, &pixel) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (i % SIDE, i / SIDE);
        let inside = (7..26).contains(&x) && (11..34).contains(&y);
        let expected = if inside {
            u32::MAX
        } else {
            0xff12_3400 + i as u32
        };
        let got = u32::from_le_bytes(pixel);
        if got != expected {
            eprintln!("partial ({x},{y}) {got:08x} expected {expected:08x}");
            return false;
        }
    }
    true
}
