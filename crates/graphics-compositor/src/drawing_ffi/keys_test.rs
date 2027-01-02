//! Original shader selection workload from mfws.c at 2bcf1b8.
//! Decode every field using the original key layout, including reserved bits.
use super::{ClientDraw, Inputs};
use crate::pipeline;
use crate::stage::{Raster, Stages};
use core::ffi::CStr;

const PROGRAMS: [u32; 31] = [
    1, 31, 2, 3, 4, 5, 6, 33, 34, 35, 36, 37, 38, 65, 66, 67, 68, 69, 70, 97, 98, 99, 100, 101,
    102, 129, 130, 131, 132, 133, 134,
];

fn project(
    draw: &ClientDraw,
    stages: &Stages,
    raster: &Raster,
    table: &mut [u32; 31],
    variant: i32,
) -> (u64, u64, u32) {
    let off = |name: &CStr| match name.to_bytes() {
        b"copytrim" => variant & 64 != 0,
        b"videofilter" => variant & 128 != 0,
        _ => panic!("unexpected switch {name:?}"),
    };
    // SAFETY: The entire draw is initialized and borrowed through both
    // projections. Each parameter pointer is null or names a static array.
    let fields = unsafe { Inputs::project(core::ptr::from_ref(draw).cast()) };
    // SAFETY: Every stage-specific field, including the optional copy
    // rectangle and matrix coefficients, is available for the active input.
    let base = unsafe { fields.settings(stages, raster, off) }.key();
    let (extra, blocks) = pipeline::texture_keys(table, stages, |slot, format| {
        // SAFETY: Only the two live texture slots can be selected here.
        unsafe { fields.texture(slot, format, off) }
    });
    (base, extra, blocks)
}

fn check_textures(
    (key, blocks): (u64, u32),
    ids: [u64; 2],
    clamps: [bool; 2],
    texels: bool,
    mix: [bool; 2],
    table: &[u32; 31],
) {
    assert_eq!(key & ((1 << 47) - 1), 0);
    assert_eq!([key >> 47 & 31, key >> 52 & 31], ids);
    assert_eq!([key >> 57 & 1 != 0, key >> 58 & 1 != 0], clamps);
    assert_eq!(key >> 59 & 1 != 0, texels);
    assert_eq!(key >> 60 & 1, 0);
    assert_eq!([key >> 61 & 1 != 0, key >> 62 & 1 != 0], mix);
    assert_eq!(key >> 63, 0);
    assert_eq!(blocks, u32::from(ids[0] != 0) + u32::from(ids[1] != 0));
    let expected = ids.map(|id| {
        if id == 0 {
            0
        } else {
            PROGRAMS[id as usize - 1]
        }
    });
    assert_eq!(pipeline::programs(table, key), expected);
}

fn operation_bits(op: i32, format: i32, i: i32) -> i32 {
    match op {
        14 => (i & 1) + 2 * (i % 3),
        // Only the consecutive values -2, -1, 0 leave all three channels
        // nonpositive. Variant 254 leaves a positive channel across the
        // wrap to variants 0 and 1, including the first variable-blur draw.
        15 => [0, 1, 2, 0][i as usize % 4] + 4 * i32::from(i % 5 != 2),
        19 if i % 8 == 1 && format == 6 && i & (32 | 64) == 0 => 5,
        19 => i % 8,
        20 => i32::from(i % 25 == 0) + (i & 1) * [2, 2, 6][i as usize % 3],
        21 => i % 4,
        22 => {
            let mode = match i % 111 {
                0 => 0,
                1..=8 => 1,
                n => 3 - (n % 2),
            };
            mode + (i & 1) * 4
        }
        23 => i % 16,
        _ => 0,
    }
}

fn check_variant(result: (u64, u64, u32), op: i32, format: i32, i: i32) {
    let (key, extra, blocks) = result;
    let used = [i & 1 != 0, i & 2 != 0];
    let linear = [i & 5 == 5, i & 10 == 10];
    let target = i % 17;
    let field = |shift: u32, mask: u64| ((key >> shift) & mask) as i32;
    assert_eq!(
        [
            field(0, 31),
            field(5, 31),
            field(10, 31),
            field(15, 15),
            field(19, 1),
            field(20, 15),
            field(24, 1),
            field(25, 1),
            field(26, 1),
            field(27, 15),
            field(31, 15),
            field(35, 31),
            field(40, 1),
            field(41, 1),
            field(42, 1),
        ],
        [
            op,
            i % 25,
            i / 3 % 25,
            format,
            i32::from(linear[0]),
            15 - format,
            i32::from(linear[1]),
            i & 1,
            i32::from(matches!(target, 4 | 8 | 9)),
            i % 10,
            i % 9,
            operation_bits(op, format, i),
            i32::from(target == 5),
            i32::from(target == 8),
            i32::from(target == 9),
        ],
        "op {op}, format {format}, variant {i}"
    );
    assert_eq!(key >> 43, 0);

    // Opcode 7 is unsupported. A missing payload suppresses even a valid ID.
    let ids = [0, 1].map(|slot| {
        if used[slot] && i & 16 == 0 {
            [0, 1, 3, 4, 5, 6, 7, 0][(i as usize + slot) % 8]
        } else {
            0
        }
    });
    let clamps = ids.map(|id| id != 0 && i & 8 != 0);
    let video = (format >= 14 && linear[0]) || (format <= 1 && linear[1]);
    let texels = video && (i % 7 == 0 || i & (32 | 64 | 128) != 0);
    let mix = [used[0] && i % 3 == 2, used[1] && i % 3 == 1];
    check_textures((extra, blocks), ids, clamps, texels, mix, &PROGRAMS);
}

#[test]
fn pipeline_keys_and_dense_program_table() {
    static PAYLOAD: [f32; 256] = [0.0; 256];
    // SAFETY: The client layout consists only of integers, floats and raw
    // pointers. Zero initializes every field, including the unused textures.
    let mut draw: ClientDraw = unsafe { core::mem::zeroed() };
    let mut stages = Stages {
        op: 0,
        inputs: [0; 2],
        count: 2,
        used: [true; 2],
        formats: [0; 2],
    };
    let mut raster = Raster::default();
    let mut table = [0; 31];
    for texture in &mut draw.textures {
        texture.width = 8;
        texture.height = 4;
        texture.chroma_width = 4;
        texture.chroma_height = 3;
        texture.pitch = 16;
        texture.parameters = PAYLOAD.as_ptr();
        texture.linear = 1;
    }

    for i in 0..48 {
        draw.textures[0].program = 1 + i % 6 + ((i / 6) << 5);
        draw.textures[1].program = if i % 2 == 0 { 31 } else { 1 };
        draw.textures[1].clamp = 1;
        let (base, extra, blocks) = project(&draw, &stages, &raster, &mut table, 0);
        assert_eq!(base, (1 << 19) | (1 << 24));
        let count = (i as usize + 2).min(31);
        assert_eq!(&table[..count], &PROGRAMS[..count]);
        assert!(table[count..].iter().all(|&entry| entry == 0));
        let first = match i {
            0 => 1,
            1..=29 => u64::from(i + 2),
            _ => 0,
        };
        let second = 2 - u64::from(i % 2);
        check_textures(
            (extra, blocks),
            [first, second],
            [false, true],
            false,
            [false; 2],
            &table,
        );
    }
    assert_eq!(table, PROGRAMS);

    for op in 0..24 {
        stages.op = op;
        for format in 0..16 {
            stages.formats = [format, 15 - format];
            for i in 0..256 {
                stages.inputs = [i % 25, i / 3 % 25];
                stages.used = [i & 1 != 0, i & 2 != 0];
                stages.count = if stages.used[1] { 2 } else { i & 1 };
                raster.hardware_blend = i & 1;
                raster.shader_blend = i % 10;
                draw.dst.fmt = i % 17;
                draw.texfn = i % 9;
                draw.blur_taps = i % 111;
                draw.blur_sym = i % 3;
                draw.blur_div_a = i & 1;
                draw.vb[2] = (i % 4) as f32;
                draw.vb[9 + i as usize % 3] = (i % 5 - 2) as f32;
                draw.copy_edge = i % 16;
                draw.copy_rc[2] = if i & 32 != 0 { 6.0 } else { 7.0 };
                draw.copy_rc[3] = 3.0;
                draw.glass_cm_ok = i & 1;
                draw.glass_mlc = (i % 3 - 1) as f32;
                for (slot, texture) in draw.textures.iter_mut().enumerate() {
                    let index = i + slot as i32;
                    texture.program = (index % 8) as u32;
                    texture.parameters = if i & 16 != 0 {
                        core::ptr::null()
                    } else {
                        PAYLOAD.as_ptr()
                    };
                    texture.clamp = (i & 8) as u8;
                    texture.linear = i & (4 << slot);
                    texture.next_mix = (index % 3 - 1) as f32;
                    texture.pitch = 16 + ((i as u32 >> 5) & 1);
                    texture.chroma_height = if i & 64 != 0 { 2 } else { 3 };
                    texture.matrix[1] = u8::from(i % 7 == 0) as f32;
                }
                let result = project(&draw, &stages, &raster, &mut table, i);
                check_variant(result, op, format, i);
                assert_eq!(table, PROGRAMS);
            }
        }
    }
}
