//! Per-entry AIR call state. The interface is fixed before the first call,
//! while tile publications, resource masks and lowering flags stay live.

use super::{
    Builder, Def,
    interface::Info,
    simd::{State, Tile},
    values::Values,
};
use crate::air2nir::{
    imageblock,
    interface::{FRAGMENT, Interface},
    texture,
};
use crate::llvm::ir::flow::Block;
use core::ffi::c_void;

pub(crate) struct Calls<'a> {
    size: Option<Def<'a>>,
    base: Option<Def<'a>>,
    offsets: [u32; 8],
    targets: [u32; 8],
    tile: Option<State>,
    graph: *mut c_void,
    gradients: bool,
    subgroups: bool,
    members: u32,
    pub(crate) fragment: bool,
    pub(crate) opencl: bool,
}

impl<'a> Calls<'a> {
    /// # Safety
    /// Supply the graph that owns these values. Its block map must be
    /// complete before the first call and live throughout emission.
    pub(crate) unsafe fn new(graph: *mut c_void, io: Interface, values: &Values<'a>) -> Self {
        Self {
            size: values.size,
            base: values.base,
            offsets: io.offsets,
            targets: io.targets,
            tile: io.simd32.then(|| State::new(io.uniform_args)),
            graph,
            gradients: false,
            subgroups: false,
            members: io.members,
            fragment: io.stage == FRAGMENT,
            opencl: io.opencl,
        }
    }

    pub(crate) fn flags(&self) -> (bool, bool) {
        (self.subgroups, self.gradients)
    }

    pub(crate) fn allocation(
        &self,
        builder: Builder<'a>,
        info: &Info,
    ) -> Option<imageblock::Allocation> {
        if info.imageblock_pixel_bytes == 0 || self.base.is_none() {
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
        imageblock::Layout {
            size: self.size,
            base: self.base,
            offsets: &self.offsets[..members],
            targets: &self.targets[..members],
            pixel_bytes: info.imageblock_pixel_bytes,
            texture_mask: info.texture_mask,
        }
    }

    pub(crate) fn tile(&mut self) -> Option<Tile<'a, '_>> {
        self.tile.as_mut().map(|state| Tile {
            state,
            blocks: self.graph,
            same_block: pectin_air_same_block,
        })
    }

    pub(crate) fn texture(&mut self, info: &mut Info, effects: texture::Effects) {
        if let Some(slot @ 0..16) = effects.slot {
            info.texture_dim[slot as usize] = effects.dimension;
        }
        self.gradients |= effects.gradients;
    }

    pub(crate) fn subgroups(&mut self, used: bool) {
        self.subgroups |= used;
    }
}

// SAFETY: Each Mesa adapter acts synchronously on the current shader.
unsafe extern "C" {
    fn pectin_air_same_block<'a>(graph: *mut c_void, block: Block<'a>, value: Def<'a>) -> bool;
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
