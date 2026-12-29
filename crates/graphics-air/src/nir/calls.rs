//! Borrow the bound interface, mutable call effects and optional tile state
//! for one complete LLVM function. No field reference crosses a cache lookup.

use super::{
    Builder, Def,
    interface::Info,
    simd::{SameBlock, State, Tile},
};
use crate::air2nir::{imageblock, texture};
use core::{ffi::c_void, mem::offset_of};

#[repr(C)]
pub(crate) struct Calls<'a> {
    size: Def<'a>,
    base: Def<'a>,
    offsets: *const [u32; 8],
    targets: *const [u32; 8],
    tile: *mut State,
    blocks: *mut c_void,
    same_block: SameBlock<'a>,
    gradients: *mut bool,
    subgroups: *mut bool,
    members: u32,
    pub(crate) fragment: bool,
    pub(crate) opencl: bool,
}

const _: () = {
    type Raw = Calls<'static>;
    assert!(size_of::<Raw>() == 80 && align_of::<Raw>() == 8);
    assert!(offset_of!(Raw, size) == 0 && offset_of!(Raw, base) == 8);
    assert!(offset_of!(Raw, offsets) == 16 && offset_of!(Raw, targets) == 24);
    assert!(offset_of!(Raw, tile) == 32 && offset_of!(Raw, blocks) == 40);
    assert!(offset_of!(Raw, same_block) == 48 && offset_of!(Raw, gradients) == 56);
    assert!(offset_of!(Raw, subgroups) == 64 && offset_of!(Raw, members) == 72);
    assert!(offset_of!(Raw, fragment) == 76 && offset_of!(Raw, opencl) == 77);
};

impl<'a> Calls<'a> {
    pub(crate) fn flags(&self) -> (bool, bool) {
        // SAFETY: Emission has finished writing these initialized flags.
        unsafe { (*self.subgroups, *self.gradients) }
    }

    pub(crate) fn allocation(
        &self,
        builder: Builder<'a>,
        info: &Info,
    ) -> Option<imageblock::Allocation> {
        if info.imageblock_pixel_bytes == 0 || self.base.0.is_null() {
            return None;
        }
        Some(imageblock::allocate(
            builder.shared_size(),
            info.imageblock_min_w,
            info.imageblock_min_h,
            info.imageblock_pixel_bytes,
        ))
    }

    pub(crate) fn layout(&self, info: &Info) -> imageblock::Layout<'a, '_> {
        let members = self.members.min(8) as usize;
        // SAFETY: The immutable interface arrays are initialized at binding.
        // Reload the mask by value after any preceding argument-buffer load.
        unsafe {
            imageblock::Layout {
                size: (!self.size.0.is_null()).then_some(self.size),
                base: (!self.base.0.is_null()).then_some(self.base),
                offsets: &(&*self.offsets)[..members],
                targets: &(&*self.targets)[..members],
                pixel_bytes: info.imageblock_pixel_bytes,
                texture_mask: info.texture_mask,
            }
        }
    }

    pub(crate) fn tile(&mut self) -> Option<Tile<'a, '_>> {
        // SAFETY: Only a 32-wide tile function lends state. The translator
        // owns it exclusively, and the lookup reads only the block map.
        unsafe { self.tile.as_mut() }.map(|state| Tile {
            state,
            blocks: self.blocks,
            same_block: self.same_block,
        })
    }

    pub(crate) fn texture(&mut self, info: &mut Info, effects: texture::Effects) {
        if let Some(slot @ 0..16) = effects.slot {
            info.texture_dim[slot as usize] = effects.dimension;
        }
        // SAFETY: The translator exclusively holds the initialized flag.
        unsafe { *self.gradients |= effects.gradients };
    }

    pub(crate) fn subgroups(&mut self, used: bool) {
        // SAFETY: The shader's flag is initialized and exclusively held.
        unsafe { *self.subgroups |= used };
    }
}

// SAFETY: Each Mesa adapter acts synchronously on the current shader.
unsafe extern "C" {
    fn pectin_nir_demote(b: Builder<'_>);
    fn pectin_nir_workgroup_fence(b: Builder<'_>);
    fn pectin_nir_writes_memory(b: Builder<'_>);
}

impl Builder<'_> {
    pub(crate) fn demote(self) {
        // SAFETY: The insertion cursor belongs to this builder.
        unsafe { pectin_nir_demote(self) };
    }

    pub(crate) fn workgroup_fence(self) {
        // SAFETY: This orders shared memory and SSBOs at the current cursor.
        unsafe { pectin_nir_workgroup_fence(self) };
    }

    pub(crate) fn writes_memory(self) {
        // SAFETY: The adapter sets only the shader info bitfield.
        unsafe { pectin_nir_writes_memory(self) };
    }
}
