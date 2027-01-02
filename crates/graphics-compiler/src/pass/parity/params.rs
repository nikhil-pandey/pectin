//! Texture planes and spans at 3c9b1d9 and parameter packing at dc83be0.
use super::{SIZES, Texture};
use crate::pass_ffi::parity;
use core::array::from_fn;
use pectin_graphics_layout::binding::Texture as Binding;

fn layout(t: Texture, plane: u32) -> Texture {
    let mut b = Binding {
        handle: t.handle,
        va: t.va,
        offset: t.offset,
        width: t.width,
        height: t.height,
        pitch: t.pitch,
        pixel_format: t.pixel_format,
        swizzle: t.swizzle,
        kind: t.kind,
        layers: t.layers,
        levels: t.levels,
        level_offset: t.level_offset,
        level_pitch: t.level_pitch,
        generation: t.generation,
        gpu_clean: t.gpu_clean,
        no_post_sync: t.no_post_sync,
        owned_bo: t.owned_bo,
        surface_id: t.surface_id,
    };
    if plane == 0 {
        b.bind_depth();
    } else {
        b.bind_stencil(plane == 2);
    }
    Texture {
        handle: b.handle,
        va: b.va,
        offset: b.offset,
        width: b.width,
        height: b.height,
        pitch: b.pitch,
        pixel_format: b.pixel_format,
        swizzle: b.swizzle,
        kind: b.kind,
        layers: b.layers,
        levels: b.levels,
        level_offset: b.level_offset,
        level_pitch: b.level_pitch,
        generation: b.generation,
        gpu_clean: b.gpu_clean,
        no_post_sync: b.no_post_sync,
        owned_bo: b.owned_bo,
        surface_id: b.surface_id,
    }
}

fn reference_plane(mut t: Texture, plane: u32) -> Texture {
    if plane == 0 {
        if t.pixel_format == 260
            && t.owned_bo != 0
            && t.kind == 0
            && t.layers <= 1
            && t.levels <= 15
        {
            t.pixel_format = 252;
            t.pitch /= 2;
            for i in 0..t.levels as usize {
                t.level_pitch[i] /= 2;
            }
        }
    } else if t.kind != 0 && t.kind != 6 {
        t.handle = 0;
    } else {
        if plane == 2 {
            let image =
                t.pitch
                    .wrapping_mul(t.height)
                    .wrapping_mul(if t.kind == 6 { 2 } else { 1 });
            t.offset = t.offset.wrapping_add(image / 2);
        }
        t.pixel_format = 253;
        t.levels = 1;
    }
    t
}

fn span(t: &Texture, side: u32) -> u32 {
    let layers = t.layers.max(1);
    let rows = t.height.wrapping_add(side).wrapping_sub(1) / side;
    let mut bytes = t
        .pitch
        .wrapping_mul(rows)
        .wrapping_mul(layers)
        .wrapping_mul(if t.kind == 6 { 2 } else { 1 });
    for level in 1..t.levels.clamp(1, 15) as usize {
        let h = (t.height >> level).max(1);
        let images = if t.kind == 4 {
            (layers >> level).max(1)
        } else {
            layers
        };
        if t.level_offset[level] >= t.offset {
            let end = (t.level_offset[level] - t.offset).wrapping_add(
                t.level_pitch[level]
                    .wrapping_mul(h.div_ceil(side))
                    .wrapping_mul(images),
            );
            bytes = bytes.max(end);
        }
    }
    bytes
}

pub(super) fn planes() {
    let mut views = 0;
    for kind in 0..8 {
        for levels in 0..=16 {
            for flags in 0..32 {
                let t = Texture {
                    kind,
                    handle: 1,
                    offset: 4096,
                    levels,
                    layers: if flags & 4 != 0 { 17 } else { 1 },
                    height: if flags & 8 != 0 { u32::MAX } else { 47 },
                    pitch: if flags & 16 != 0 { u32::MAX } else { 640 },
                    pixel_format: if flags & 1 != 0 { 260 } else { 253 },
                    owned_bo: flags & 2,
                    level_offset: from_fn(|i| if i == 3 { 0 } else { 4096 + 4096 * i as u32 }),
                    level_pitch: from_fn(|i| 512 - 13 * i as u32),
                    ..Texture::default()
                };
                for plane in 0..3 {
                    let actual = layout(t, plane);
                    let expected = reference_plane(t, plane);
                    assert_eq!(actual, expected);
                    for side in 1..=12 {
                        assert_eq!(actual.byte_span(side), span(&expected, side));
                    }
                    views += 1;
                }
            }
        }
    }
    println!("Matched {views} texture views");
}

// Stencil UIF parameters differ from the raster pitch even at level zero.
fn pitch(t: &Texture) -> u32 {
    if t.pixel_format == 253 {
        0x80000000 | t.height
    } else {
        t.pitch
    }
}

fn mip(t: &Texture, index: usize, base: u32) -> [u32; 4] {
    let level = index.min(t.levels.clamp(1, 15) as usize - 1);
    let w = (t.width >> level).max(1);
    let h = (t.height >> level).max(1);
    let stride = if level == 0 {
        base
    } else {
        t.level_pitch[level]
    };
    let offset = if level == 0 || t.level_offset[level] < t.offset {
        0
    } else {
        t.level_offset[level] - t.offset
    };
    [w, h, stride, offset]
}

fn compute(
    grid: [u32; 3],
    width: u32,
    height: u32,
    mask: u32,
    inputs: &[Texture; 32],
) -> [u32; 1128] {
    let mut words = [0; 1128];
    words[..3].copy_from_slice(&grid);
    words[272 / 4] = width;
    words[272 / 4 + 1] = height;
    for (slot, t) in inputs[..16].iter().enumerate() {
        if mask & (1 << slot) == 0 {
            continue;
        }
        let last = if t.pixel_format == 543 {
            0
        } else {
            t.levels.clamp(1, 15) - 1
        };
        let start = (16 + 16 * slot) / 4;
        words[start..start + 4].copy_from_slice(&[t.width, t.height, pitch(t), last]);
        words[(4128 + 16 * slot) / 4] = t.layers.max(1);
        for l in 0..15 {
            let at = (288 + (slot * 15 + l) * 16) / 4;
            words[at..at + 4].copy_from_slice(&mip(t, l, t.pitch));
        }
    }
    words
}

fn render(base: i32, mask: u32, inputs: &[Texture; 32]) -> (u32, [u32; 2240]) {
    let slots = 32 - mask.leading_zeros();
    let bytes = if slots == 0 { 528 } else { 768 + slots * 256 };
    let mut words = [0; 2240];
    words[0] = base as u32;
    for (slot, t) in inputs.iter().enumerate() {
        let at = (16 + 16 * slot) / 4;
        words[at..at + 4].copy_from_slice(&[t.width, t.height, pitch(t), t.layers.max(1)]);
    }
    for slot in 0..slots as usize {
        if mask & (1 << slot) == 0 {
            continue;
        }
        let t = if slot < 16 {
            &inputs[slot + 16]
        } else {
            &inputs[slot - 16]
        };
        if t.handle == 0 {
            continue;
        }
        let start = (768 + slot * 256) / 4;
        for l in 0..15 {
            let at = start + l * 4;
            words[at..at + 4].copy_from_slice(&mip(t, l, pitch(t)));
        }
        words[start + 15 * 4] = t.levels.clamp(1, 15) - 1;
    }
    (bytes, words)
}

pub(super) fn packing() {
    let grid = [11, 32, 7];
    for trial in 0..4096u32 {
        let inputs = from_fn(|index| {
            let i = index as u32;
            let n = trial + i;
            Texture {
                handle: n % 5,
                width: SIZES[n as usize % SIZES.len()],
                height: i * 31,
                layers: n % 6,
                levels: n % 18,
                pitch: 64 * i,
                offset: 512,
                pixel_format: [70, 115, 253, 543][n as usize % 4],
                level_offset: from_fn(|l| if l == 0 { 0 } else { 128 * l as u32 + i }),
                level_pitch: from_fn(|l| if l == 0 { 0 } else { i + 32 * l as u32 }),
                ..Texture::default()
            }
        });
        let mask = match trial {
            0 => 0,
            1..=32 => 1 << (trial - 1),
            _ => trial.wrapping_mul(2654435761),
        };
        let base = trial as i32 - 2048;
        let expected = compute(grid, trial, 17, mask, &inputs);
        let (bytes, original) = render(base, mask, &inputs);
        let (after, port) = parity::parameters(&inputs, grid, trial, mask, base, bytes);
        assert_eq!(expected, after);
        assert_eq!(original, port);
    }
}
