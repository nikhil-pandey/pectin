//! Fragment keys from the Pectin C comparison at 8d8e538c. Construct the
//! expected bytes by Mesa field offset, independent of the Rust key records.

use super::{Blend, FragmentKey, Samples, Target, Targets};

// Index by the original mf_format numbers through RGB9E5. Higher values,
// including the out-of-range inputs, use PIPE_FORMAT_R8G8B8A8_UNORM.
const PIPE_FORMATS: [u32; 59] = [
    84, 84, 13, 56, 73, 84, 84, 84, 54, 53, 24, 22, 21, 81, 82, 114, 346, 346, 46, 13, 114, 84,
    124, 309, 307, 301, 301, 77, 74, 78, 76, 80, 45, 49, 50, 48, 52, 17, 14, 18, 16, 20, 112, 57,
    58, 60, 61, 62, 64, 85, 86, 88, 84, 84, 84, 84, 84, 84, 367,
];
// Both the disabled and the out-of-range operations select COPY.
const LOGIC: [u32; 18] = [12, 0, 15, 12, 3, 10, 5, 8, 7, 14, 1, 6, 9, 4, 2, 13, 11, 12];
// Each target has separate RGB and alpha (function, source, destination) triples.
const BLEND: [[u32; 6]; 8] = [
    [0, 1, 2, 1, 3, 4],
    [1, 2, 3, 2, 4, 5],
    [2, 3, 4, 3, 5, 6],
    [3, 4, 5, 4, 6, 7],
    [4, 5, 6, 0, 7, 8],
    [0, 6, 7, 1, 8, 9],
    [1, 7, 8, 2, 9, 10],
    [2, 8, 9, 3, 10, 11],
];

fn color(key: &mut [u8; 296], slot: usize, format: u32) {
    let offset = 28 + slot * 8;
    key[offset..offset + 4].copy_from_slice(&format.to_ne_bytes());
    key[offset + 4..offset + 8].copy_from_slice(&[0, 1, 2, 3]);
}

fn expected(first: u32, op: u8, written: u64, mode: usize, count: usize) -> ([u8; 296], u8) {
    let mut key = [0; 296];
    key[..4].copy_from_slice(&(first << 24).to_ne_bytes());
    key[4] = 1; // Last geometry stage.
    key[12] = (op >> 3) & 1; // Points.
    key[16] = op & 1; // MSAA.
    key[17] = u8::from(op & 3 == 3); // Alpha to coverage requires MSAA.
    key[18] = u8::from(op & 5 == 4 && written & 0xfe0 == 0); // Alpha to one on RT0 only.
    key[27] = ((1u16 << (op % 9)) - 1) as u8; // Clip planes.
    key[284..288].copy_from_slice(&LOGIC[op as usize].to_ne_bytes());

    if count == 0 {
        // A depth-only pass or a shader with no output writes no colors.
        if first & 2 == 0 && written != 0 {
            key[22] = [1, 1, 3][mode];
        }
        key[23] = (first & 1) as u8;
        key[24] = [0, 1, 3][mode];
        color(&mut key, 0, [84, 13, 13][mode]);
        if mode == 2 {
            color(&mut key, 1, 73);
        }
        return (key, 0);
    }

    key[20] = op & 1; // Software blending.
    key[22] = ((written >> 4) & ((1 << count) - 1)) as u8;
    let mut clamp = 0;
    for (slot, blend) in BLEND.iter().enumerate().take(count) {
        let format = first as usize + slot;
        color(
            &mut key,
            slot,
            PIPE_FORMATS.get(format).copied().unwrap_or(84),
        );
        if matches!(format, 0..=2 | 4 | 10..=14 | 18 | 19 | 27..=51 | 58) {
            key[24] |= 1 << slot; // Float32 and integer writes.
        }
        if matches!(format, 43..=51 | 58) {
            key[25] |= 1 << slot; // Normalized integers and RGB9E5.
        }
        if (46..=51).contains(&format) {
            key[26] |= 1 << slot; // Signed normalized integers.
        }
        if format == 42 {
            clamp |= 1 << slot;
        }
        if op & 1 != 0 {
            for (index, field) in blend.iter().enumerate() {
                let offset = 92 + 24 * slot + 4 * index;
                key[offset..offset + 4].copy_from_slice(&field.to_ne_bytes());
            }
        }
    }
    (key, clamp)
}

#[allow(
    unsafe_code,
    reason = "inspect the complete disk cache key including padding"
)]
fn key_bytes(key: FragmentKey) -> [u8; 296] {
    #[repr(C, align(4))]
    struct Storage([u8; 296]);

    let mut output = Storage([0xa5; 296]);
    // SAFETY: FragmentKey has the checked size and alignment of Storage. Its
    // repr(C) fields include explicit, initialized arrays for every padding
    // byte, including the end of BaseKey. It contains no references or owners.
    unsafe { output.0.as_mut_ptr().cast::<FragmentKey>().write(key) };
    output.0
}

#[test]
fn fragment_keys_and_clamp_masks() {
    let mut cases = 0;
    for first in 0..=97 {
        let formats: [u32; 8] = core::array::from_fn(|i| first + i as u32);
        for op in 0..=17 {
            let samples = Samples {
                msaa: op & 1 != 0,
                alpha_to_coverage: op & 2 != 0,
                alpha_to_one: op & 4 != 0,
                points: op & 8 != 0,
                clip_distances: op % 9,
                logic_op: op,
                software_blend: op & 1 != 0,
                blend: core::array::from_fn(|i| {
                    let i = i as u8;
                    Blend {
                        src_rgb: i + 1,
                        dst_rgb: i + 2,
                        op_rgb: i % 5,
                        src_a: i + 3,
                        dst_a: i + 4,
                        op_a: (i + 1) % 5,
                    }
                }),
            };
            for written in [0, 1, 0x10, 0x550, 0xff0] {
                let mut compare = |mode: usize, count: usize| {
                    let targets = Targets {
                        mode: [Target::Rgba, Target::Unsigned, Target::Xr10][mode],
                        swap: count == 0 && first & 1 != 0,
                        depth_only: count == 0 && first & 2 != 0,
                        mask: first << 24,
                        formats: &formats[..count],
                        ..Targets::default()
                    };
                    let (key, clamp) = expected(first, op, written, mode, count);
                    let actual = key_bytes(targets.key(written, &samples));
                    let case = (first, op, written, mode, count);
                    assert_eq!(targets.clamp_mask(), clamp, "clamp mask for {case:?}");
                    assert_eq!(actual, key, "fragment key for {case:?}");
                    cases += 1;
                };
                for mode in 0..=2 {
                    compare(mode, 0);
                }
                for count in 1..=8 {
                    compare(0, count);
                }
            }
        }
    }
    assert_eq!(cases, 97_020);
}
