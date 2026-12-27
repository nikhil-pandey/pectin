//! Texture and sampler state baked into each stage of a render variant.

use crate::pass::{BindingStatus, Texture};
use crate::texture::{Key, SLOTS, Sampler};
use core::mem::offset_of;

pub(crate) const INLINE: usize = 8;

// Vertex resources require exact bindings. Only the TMU classes of the
// fragment resources are predictable before the first draw.
pub(crate) fn predictable(
    vertex_textures: u32,
    vertex_samplers: u32,
    fragment_textures: u32,
    fragment_samplers: u32,
    tmu_textures: u32,
    tmu_samplers: u32,
) -> bool {
    vertex_textures == 0
        && vertex_samplers == 0
        && fragment_textures & !tmu_textures == 0
        && fragment_samplers & !tmu_samplers == 0
}

pub(crate) fn predict_bindings(mask: u32, textures: &mut [Texture; SLOTS]) {
    for (slot, texture) in textures.iter_mut().enumerate() {
        if mask & (1 << slot) != 0 {
            texture.predict();
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct StageStatus {
    status: BindingStatus,
    slot: u8,
    expected: u8,
}

const _: () = {
    assert!(size_of::<StageStatus>() == 3 && align_of::<StageStatus>() == 1);
    assert!(offset_of!(StageStatus, status) == 0);
    assert!(offset_of!(StageStatus, slot) == 1);
    assert!(offset_of!(StageStatus, expected) == 2);
};

pub(crate) struct StageKey<'a> {
    pub formats: &'a mut [u8; SLOTS],
    pub swizzles: &'a mut [u32; SLOTS],
    pub samplers: &'a mut [Key; SLOTS + INLINE],
}

impl StageKey<'_> {
    pub(crate) fn prepare<'a>(
        self,
        texture_mask: u32,
        sampler_mask: u32,
        mut texture: impl FnMut(usize) -> Option<(&'a Texture, u8)>,
        mut sampler: impl FnMut(usize) -> Sampler,
        inline: impl Iterator<Item = Key>,
    ) -> StageStatus {
        for slot in 0..SLOTS {
            if texture_mask & (1 << slot) == 0 {
                continue;
            }
            // Unbound render textures read as zero.
            let Some((bound, dimension)) = texture(slot) else {
                continue;
            };
            let key = bound.key(dimension, true, true, false);
            if !matches!(key.status, BindingStatus::Ready) {
                return StageStatus {
                    status: key.status,
                    slot: slot as u8,
                    expected: key.expected,
                };
            }
            self.formats[slot] = key.format;
            self.swizzles[slot] = key.swizzle;
        }
        for (slot, key) in self.samplers[..SLOTS].iter_mut().enumerate() {
            if sampler_mask & (1 << slot) != 0 {
                *key = Key::bound(sampler(slot));
            }
        }
        for (key, decoded) in self.samplers[SLOTS..].iter_mut().zip(inline) {
            *key = decoded;
        }
        StageStatus::default()
    }
}
