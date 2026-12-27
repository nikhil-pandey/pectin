//! Parameter UBO layouts shared with the Metal shader lowering passes.
//! The mapped buffer is zeroed by the caller, including unused slots.
#![forbid(unsafe_code)]

use super::{MAX_LEVELS, Texture};
use crate::texture::SLOTS;

const HEADER: usize = 4;
const IMAGEBLOCK: usize = HEADER + SLOTS * 4;
const MIPS: usize = IMAGEBLOCK + 4;
const LAYERS: usize = MIPS + SLOTS * MAX_LEVELS * 4;
pub(crate) const COMPUTE_WORDS: usize = LAYERS + SLOTS * 4 + 32;
const RENDER_MIPS: usize = 768 / 4;
const SLOT_WORDS: usize = (MAX_LEVELS + 1) * 4;

const _: () = {
    assert!(SLOTS == 16 && MAX_LEVELS == 15);
    assert!(COMPUTE_WORDS == 1128);
    assert!(HEADER == 4 && IMAGEBLOCK == 68 && MIPS == 72 && LAYERS == 1032);
    assert!(RENDER_MIPS == 192 && SLOT_WORDS == 64);
};

pub(crate) fn render_words(mask: u32) -> usize {
    if mask == 0 {
        HEADER + 2 * SLOTS * 4
    } else {
        RENDER_MIPS + (32 - mask.leading_zeros()) as usize * SLOT_WORDS
    }
}

// Duplicate the final level so every shader index has a defined entry.
// Render level zero uses the UIF layout word. Compute keeps its raster
// pitch in the mip table even when the header uses the UIF encoding.
fn levels(words: &mut [u32], texture: &Texture, pitch: u32) -> u32 {
    let last = texture.levels.clamp(1, MAX_LEVELS as u32) - 1;
    for (index, row) in words.as_chunks_mut::<4>().0[..MAX_LEVELS]
        .iter_mut()
        .enumerate()
    {
        let level = index.min(last as usize);
        let (stride, offset) = if level == 0 {
            (pitch, 0)
        } else {
            (
                texture.level_pitch[level],
                texture.level_offset[level].saturating_sub(texture.offset),
            )
        };
        *row = [
            (texture.width >> level).max(1),
            (texture.height >> level).max(1),
            stride,
            offset,
        ];
    }
    last
}

pub(crate) fn compute<'a>(
    words: &mut [u32; COMPUTE_WORDS],
    grid: [u32; 3],
    imageblock: [u32; 2],
    mut texture: impl FnMut(usize) -> Option<(&'a Texture, u32)>,
) {
    words[..3].copy_from_slice(&grid);
    words[IMAGEBLOCK..IMAGEBLOCK + 2].copy_from_slice(&imageblock);
    for slot in 0..SLOTS {
        let Some((t, pitch)) = texture(slot) else {
            continue;
        };
        let table = MIPS + slot * MAX_LEVELS * 4;
        let last = levels(&mut words[table..], t, t.pitch);
        let max_level = if t.pixel_format == 543 { 0 } else { last };
        let start = HEADER + slot * 4;
        words[start..start + 4].copy_from_slice(&[t.width, t.height, pitch, max_level]);
        words[LAYERS + slot * 4] = t.layers.max(1);
    }
}

pub(crate) fn render<'a>(
    words: &mut [u32],
    base_vertex: i32,
    mask: u32,
    mut header: impl FnMut(bool, usize) -> [u32; 4],
    mut texture: impl FnMut(bool, usize) -> Option<(&'a Texture, u32)>,
) {
    words[0] = base_vertex as u32;
    // Vertex headers come first. Mip slots have the opposite stage order.
    for slot in 0..SLOTS {
        for vertex in [true, false] {
            let start = HEADER + 4 * (slot + if vertex { 0 } else { SLOTS });
            let [width, height, pitch, layers] = header(vertex, slot);
            words[start..start + 4].copy_from_slice(&[width, height, pitch, layers.max(1)]);
        }
    }
    for slot in 0..2 * SLOTS {
        if mask & (1 << slot) == 0 {
            continue;
        }
        if let Some((t, pitch)) = texture(slot >= SLOTS, slot % SLOTS) {
            let table = &mut words[RENDER_MIPS + slot * SLOT_WORDS..];
            table[MAX_LEVELS * 4] = levels(table, t, pitch);
        }
    }
}
