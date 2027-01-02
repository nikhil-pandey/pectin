//! Compute and render binding checks from mfcs.c at 0be377c and the
//! first-error and partial-output behavior of mfcs_dispatch at 8962612.
use super::{Variant, samplers};
use crate::compiler::{Usage, variant::Dispatch};
use crate::pass::Texture;
use crate::texture::{INLINE, SLOTS, Sampler, access::MAX_LEVELS, format::parity::CATALOG};
use crate::texture_ffi::parity;

// Original binding status tags in mfcs_pass.h.
const READY: u8 = 0;
const UNSUPPORTED: u8 = 1;
const COMPRESSED: u8 = 2;
const SUBSAMPLED: u8 = 3;
const ALIGNMENT: u8 = 4;
const MIP: u8 = 5;
const KIND: u8 = 6;
const SWIZZLE: u8 = 7;
const UNBOUND_TEXTURE: u8 = 8;
const UNBOUND_SAMPLER: u8 = 9;

const GROUPS: [u32; 3] = [64, 64, 1];
const LOCAL: [u32; 3] = [8, 8, 1];

fn descriptor(format: u32, want: u8, variant: u8) -> Texture {
    let mut texture = Texture {
        handle: 1,
        height: if variant == 1 { 1 } else { 3 },
        kind: want,
        offset: 64,
        pitch: 128,
        levels: 2,
        pixel_format: format,
        swizzle: 0x0504_0302,
        ..Texture::default()
    };
    texture.level_offset[1] = 96;
    texture.level_pitch[1] = 32;
    match variant {
        1 | 2 => texture.kind = if want == 2 { 3 } else { 0 },
        3 => texture.kind = u8::MAX,
        4 => texture.offset += 1,
        5 => texture.pitch += 1,
        6 => texture.level_offset[1] = 32,
        7 => texture.level_pitch[1] += 1,
        8 => texture.level_offset[1] += 1,
        9 => texture.levels = u32::MAX,
        10 => texture.swizzle = 0x0304_0502,
        11 => texture.swizzle = u32::MAX,
        12 => texture.kind = 7,
        13 => {
            texture.pitch = 1;
            texture.offset = 1;
        }
        14 => texture.levels = 0,
        15 => texture.levels = 1,
        16 | 17 => {
            texture.levels = u32::MAX;
            texture.level_offset[1..].fill(96);
            if variant == 17 {
                texture.level_offset[MAX_LEVELS - 1] = 32;
            }
        }
        _ => {}
    }
    texture
}

pub(super) fn compare() {
    let expected = [0, 1, 2, 5, 3, 4, 7, 0, 3, 5, 6, 6, 7, 0];
    let mut cases = 0;
    for i in 0..=CATALOG.len() {
        let format = CATALOG.get(i);
        let align = format.map_or(1, |f| f.alignment());
        for (index, &want) in expected.iter().enumerate() {
            let dimension = if index == 13 { 255 } else { index as u8 };
            for mode in 0..5 {
                let render = mode == 4;
                let read = mode & 1 != 0;
                let write = mode & 2 != 0;
                let accessed = render || read || write;
                for variant in 0..18 {
                    let t = descriptor(format.map_or(u32::MAX, |f| f.metal), want, variant);
                    let key = t.key(dimension, render, read, write);
                    let status = key.status as u8;
                    let one_row =
                        t.height == 1 && ((want == 1 && t.kind == 0) || (want == 2 && t.kind == 3));
                    let swizzle = if accessed {
                        samplers::normalize(t.swizzle)
                    } else {
                        0
                    };
                    if format.is_none() && accessed {
                        assert_eq!(status, UNSUPPORTED);
                    } else if write && format.is_some_and(|f| f.tmu_only()) {
                        assert_eq!(status, COMPRESSED);
                    } else if write && format.is_some_and(|f| f.subsampled()) {
                        assert_eq!(status, SUBSAMPLED);
                    } else if format.is_some()
                        && (!t.offset.is_multiple_of(align) || !t.pitch.is_multiple_of(align))
                    {
                        assert_eq!(status, ALIGNMENT);
                    } else if format.is_some()
                        && !render
                        && t.levels > 1
                        && (t.level_offset[1] < t.offset
                            || !t.level_pitch[1].is_multiple_of(align)
                            || !t.level_offset[1].is_multiple_of(align))
                    {
                        assert_eq!((status, key.level), (MIP, 1));
                    } else if format.is_some() && !render && variant == 9 {
                        assert_eq!((status, key.level), (MIP, 2));
                    } else if format.is_some() && !render && variant == 17 {
                        assert_eq!((status, key.level), (MIP, MAX_LEVELS as u8 - 1));
                    } else if !one_row && t.kind != want {
                        assert_eq!((status, key.expected), (KIND, want));
                    } else if swizzle == u32::MAX {
                        assert_eq!(status, SWIZZLE);
                    } else {
                        assert_eq!(
                            (status, key.swizzle, key.format),
                            (READY, swizzle, format.map_or(0, |_| i as u8 + 1))
                        );
                    }
                    cases += 1;
                }
            }
        }
    }
    println!("PASS {cases} texture keys and binding diagnostics");
}

#[derive(Default)]
struct Inputs {
    usage: Usage,
    textures: [Option<(Texture, u8)>; SLOTS],
    samplers: [Option<Sampler>; SLOTS],
    bits: [u64; INLINE],
    count: u32,
}

impl Inputs {
    fn new(mask: u32) -> Self {
        let formats = [115, 70, 194, 240, u32::MAX];
        let mut input = Self {
            count: mask % 11,
            ..Self::default()
        };
        let usage = &mut input.usage;
        usage.tex_read_mask = mask;
        usage.tex_write_mask = (mask >> 2) & 0x5555;
        usage.tex_query_mask = (mask << 2) & 0xaaaa;
        usage.smp_mask = (mask * 17) & 0xffff;
        for (i, bits) in input.bits.iter_mut().take(input.count as usize).enumerate() {
            *bits = (u64::from(mask) << 40) | ((i as u64) << 16) | u64::from(mask);
        }
        for slot in 0..SLOTS {
            let variant = if slot == (mask as usize >> 8) % 16 {
                (mask as usize >> 4) % 16
            } else {
                0
            };
            if (usage.tex_read_mask | usage.tex_write_mask | usage.tex_query_mask) & (1 << slot)
                != 0
                && variant != 5
            {
                let dimension = if variant == 6 { 5 } else { 0 };
                let mut texture = Texture {
                    handle: slot as u32 + 1,
                    width: 1024,
                    height: 1024,
                    pitch: if variant == 7 { 8193 } else { 8192 },
                    pixel_format: formats[if variant < 5 { variant } else { 0 }],
                    swizzle: if variant == 8 { u32::MAX } else { 0x0304_0502 },
                    levels: if variant == 9 { 2 } else { 1 },
                    ..Texture::default()
                };
                texture.level_pitch[1] = 3;
                input.textures[slot] = Some((texture, dimension));
            }
            if usage.smp_mask & (1 << slot) != 0 && variant != 10 {
                input.samplers[slot] = Some(Sampler {
                    valid: 1,
                    addr_s: slot as u8 % 5,
                    max_aniso: slot as u8,
                    mip: (mask % 3) as u8,
                    ..Sampler::default()
                });
            }
        }
        input
    }

    fn reference(&self, grid: Option<&[u32; 3]>, output: &mut Variant) -> ([u8; 4], u32) {
        let usage = &self.usage;
        let active = usage.tex_read_mask | usage.tex_write_mask | usage.tex_query_mask;
        let mut raster = 0;
        for (slot, binding) in self.textures.iter().enumerate() {
            let bit = 1 << slot;
            if active & bit == 0 {
                continue;
            }
            let Some((texture, dimension)) = binding else {
                return ([UNBOUND_TEXTURE, slot as u8, 0, 0], raster);
            };
            let read = usage.tex_read_mask & bit != 0;
            let write = usage.tex_write_mask & bit != 0;
            let key = texture.key(*dimension, false, read, write);
            let status = key.status as u8;
            if status != 0 {
                return ([status, slot as u8, key.expected, key.level], raster);
            }
            let rgba16f = key.format != 0 && CATALOG[usize::from(key.format - 1)].metal == 115;
            if rgba16f
                && read
                && !write
                && crate::texture::access::View::from(texture).raster(&GROUPS, &LOCAL, grid)
            {
                raster |= bit;
            }
            output.formats[slot] = key.format;
            output.swizzles[slot] = key.swizzle;
        }
        for (slot, &sampler) in self.samplers.iter().enumerate() {
            if usage.smp_mask & (1 << slot) == 0 {
                continue;
            }
            let Some(sampler) = sampler else {
                return ([UNBOUND_SAMPLER, slot as u8, 0, 0], raster);
            };
            output.samplers[slot] = samplers::bound(sampler);
        }
        for (i, &bits) in self.bits.iter().take(self.count as usize).enumerate() {
            output.samplers[SLOTS + i] = samplers::decode(bits);
        }
        ([0; 4], raster)
    }
}

pub(super) fn compute() {
    let grid = [256, 256, 1];
    let mut rejected = 0;
    for mask in 0..=u32::from(u16::MAX) {
        let input = Inputs::new(mask);
        let grid = (mask & 1 != 0).then_some(&grid);
        let mut expected = Variant::default();
        let mut actual = Variant::default();
        let result = input.reference(grid, &mut expected);
        let status = parity::compute(
            Dispatch {
                usage: &input.usage,
                groups: &GROUPS,
                local: &LOCAL,
                grid,
            },
            &input.textures,
            &input.samplers,
            input.count,
            &input.bits,
            actual.stage(),
        )
        .fields();
        assert_eq!(result, status, "compute mask {mask:04x}");
        assert!(
            expected == actual,
            "partial compute key for mask {mask:04x}"
        );
        rejected += usize::from(status.0[0] != 0);
    }
    println!("PASS 65536 compute stage keys, including {rejected} rejections");
}
