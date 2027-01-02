//! Bit counts and round-to-nearest with ties away from zero through the AIR translator.
#![forbid(unsafe_code)]

use super::{Shader, Varyings, constant};
use std::{format, vec::Vec};

const SHAPES: [usize; 2] = [1, 2];
const NVAL: usize = 4;

#[derive(Debug, Default)]
struct Stored {
    components: [u64; 4],
    count: u32,
    bits: u32,
}

fn collect(bc: &[u8], name: &str, limit: usize, expected: usize) -> Option<Vec<Stored>> {
    let mut shader = Shader::translate(bc, name, false, &mut Varyings::default())?;
    for _ in 0..64 {
        if !shader.fold() {
            break;
        }
    }
    let stores = match shader.stores(limit) {
        Ok(stores) if stores.len() == expected => stores,
        result => {
            let actual = result.map_or_else(|overflow| overflow, |stores| stores.len());
            std::eprintln!("FAIL {name} got {actual} stores, want {expected}");
            return None;
        }
    };
    let mut values = Vec::with_capacity(stores.len());
    for store in stores {
        let value = store.value();
        let mut stored = Stored {
            count: value.components(),
            bits: value.bits(),
            ..Stored::default()
        };
        for c in 0..stored.count.min(4) {
            stored.components[c as usize] = constant(value, c).unwrap_or(u64::MAX);
        }
        values.push(stored);
    }
    Some(values)
}

fn expected(op: &str, width: u32, x: u64) -> u64 {
    let result = match op {
        "popcount" => x.count_ones(),
        _ if x == 0 => width,
        "ctz" => x.trailing_zeros(),
        "clz" => x.leading_zeros() - (64 - width),
        _ => unreachable!(),
    };
    u64::from(result)
}

fn bit_kernel(bc: &[u8], op: &str, width: u32) -> usize {
    let name = format!("bits_{op}_{width}");
    let want_n = SHAPES.into_iter().map(|n| NVAL.div_ceil(n) * n).sum();
    let Some(stores) = collect(bc, &name, 32, want_n) else {
        return 1;
    };
    let mask = u64::MAX >> (64 - width);
    let inputs = [0, 1, 1 << (width - 1), 0x5a5a_5a5a_5a5a_5a5a & mask];
    let mut failures = 0;
    let mut k = 0;
    for shape in SHAPES {
        for call in 0..NVAL.div_ceil(shape) {
            for lane in 0..shape {
                let index = (call * shape + lane) % NVAL;
                let x = inputs[index];
                let want = expected(op, width, x);
                let stored = &stores[k];
                let [lo, hi, ..] = stored.components;
                let ok = if width == 64 {
                    // V3D receives the low and high words in a single two-lane store.
                    stored.count == 2 && stored.bits == 32 && (lo | (hi << 32)) == want
                } else {
                    stored.count == 1 && stored.bits == width && lo == want
                };
                if !ok {
                    std::eprintln!(
                        "FAIL {name} store {k} (shape {shape}, value {index} = {x:#x}) got {stored:?}, want {width}-bit {want}"
                    );
                    failures += 1;
                }
                k += 1;
            }
        }
    }
    failures
}

fn round_kernel(bc: &[u8], name: &str, bits: u32, expected: &[u64]) -> usize {
    let Some(stores) = collect(bc, name, 16, expected.len()) else {
        return 1;
    };
    let mut failures = 0;
    for (k, (stored, &want)) in stores.iter().zip(expected).enumerate() {
        if stored.count != 1 || stored.bits != bits || stored.components[0] != want {
            std::eprintln!("FAIL {name} store {k} got {stored:?}, want {bits}-bit {want:#x}");
            failures += 1;
        }
    }
    failures
}

pub(super) fn check(bc: &[u8]) -> i32 {
    let mut failures = 0;
    for op in ["ctz", "clz", "popcount"] {
        for width in [8, 16, 32, 64] {
            failures += bit_kernel(bc, op, width);
        }
    }
    if failures == 0 {
        std::println!(
            "PASS ctz, clz and popcount at 8, 16, 32 and 64 bits, scalar and vector, count within the type and answer it"
        );
    }

    // The bit patterns distinguish +0.0 from -0.0. The float-only inputs
    // 0x3effffff and 8388609.0 would both round incorrectly with trunc(x + 0.5).
    failures += round_kernel(
        bc,
        "bits_round_f32",
        32,
        &[
            0x00000000, 0x00000000, 0xbf800000, 0x00000000, 0x40400000, 0xc0400000, 0x4b000001,
        ],
    );
    failures += round_kernel(
        bc,
        "bits_round_f16",
        16,
        &[0x0000, 0x0000, 0xbc00, 0x4200, 0xc200],
    );
    if failures != 0 {
        std::eprintln!("FAILED: {failures} failure(s)");
        return 1;
    }
    std::println!(
        "PASS round away from zero at halves, with +0.0 for a zero result, in float and half"
    );
    0
}
