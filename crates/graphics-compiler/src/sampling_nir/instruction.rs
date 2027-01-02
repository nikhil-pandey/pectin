//! Texture operand access from mfcs_tmu.h and compiler_abi.c at 9c054338.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{Alu, Builder, Def, Key, Ptr};
use crate::texture::tmu::{SampleInfo, SampleSources};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;
use pectin_graphics_air::compiler::{TextureInstruction, TextureSource};

#[repr(C)]
struct Cursor([MaybeUninit<u64>; 2]);

#[repr(C)]
struct MesaBuilder {
    cursor: Cursor,
    _controls: MaybeUninit<u64>,
    shader: Ptr,
    implementation: Ptr,
}

const _: () = {
    assert!(size_of::<Cursor>() == 16 && align_of::<Cursor>() == 8);
    assert!(size_of::<MesaBuilder>() == 40 && align_of::<MesaBuilder>() == 8);
    assert!(offset_of!(MesaBuilder, cursor) == 0 && offset_of!(MesaBuilder, shader) == 24);
    assert!(offset_of!(MesaBuilder, implementation) == 32);
};

// SAFETY: The AIR adapter checks the builder and texture record offsets.
// V3D and the compiler expose the two packed fields via their native headers.
unsafe extern "C" {
    fn pectin_nir_stage(shader: Ptr) -> i32;
    fn pectin_sample_component(tex: *const TextureInstruction) -> u8;
    #[cfg(native_texture_test)]
    safe static pectin_sample_inline_before_instr: unsafe extern "C" fn(Ptr) -> Cursor;
    #[cfg(native_texture_test)]
    fn nir_def_rewrite_uses(def: Ptr, value: Def<'_>);
    #[cfg(native_texture_test)]
    fn nir_instr_remove_v(instr: Ptr);
}

impl Alu<'_> {
    pub(super) fn shader_ptr(self) -> Ptr {
        // SAFETY: This builder borrows its active shader for the whole pass.
        unsafe { (*self.nir.cast::<MesaBuilder>()).shader }
    }

    pub(super) fn implementation(self) -> Ptr {
        // SAFETY: The current function owns the stationary builder.
        unsafe { (*self.nir.cast::<MesaBuilder>()).implementation }
    }

    #[cfg(native_texture_test)]
    /// # Safety
    /// The instruction must still be linked in this builder's shader.
    pub(super) unsafe fn before(self, instr: Ptr) {
        // SAFETY: The cursor targets the live instruction supplied by the caller.
        unsafe {
            (*self.nir.cast::<MesaBuilder>()).cursor = pectin_sample_inline_before_instr(instr)
        };
    }
}

// Re-read the source array on every lookup. Adding a LOD can relocate it.
fn source(tex: &TextureInstruction, kind: u32) -> Option<*mut TextureSource> {
    (0..tex.source_count).find_map(|index| {
        // SAFETY: Only linked or fully initialized detached instructions
        // enter this module. Mesa maintains source_count through insertion.
        unsafe {
            let entry = tex.sources.add(index as usize);
            ((*entry).kind == kind).then_some(entry)
        }
    })
}

impl<'a> Builder<'a> {
    /// # Safety
    /// Supply a live linked or detached texture with initialized source
    /// records belonging to this shader, unchanged until sampling completes.
    pub(super) unsafe fn sample(self, instruction: Ptr, key: Key, coord: Def<'a>) -> Def<'a> {
        // SAFETY: The caller retains the texture and all its source records.
        let tex = unsafe { &*instruction.cast::<TextureInstruction>() };
        let info = SampleInfo {
            opcode: tex.opcode,
            dimension: tex.dimension,
            array: tex.array,
            shadow: tex.shadow,
        };
        let read = |kind| {
            let entry = source(tex, kind)?;
            // SAFETY: Each initialized SSA operand belongs to the same shader.
            let raw = unsafe { (*entry).value };
            NonNull::new(raw).map(|value| Def(value, PhantomData))
        };
        info.lower(self, key, coord, |comparison, level, bias| {
            let offset = read(3);
            SampleSources {
                offset,
                comparison: comparison.then(|| read(2)).flatten(),
                lod: level.then(|| read(5)).flatten(),
                bias: bias.then(|| read(4)).flatten(),
                minimum: read(6),
                coord_components: if tex.array { tex.coordinates as u8 } else { 0 },
                // SAFETY: Mesa owns the packed gather selector.
                component: unsafe { pectin_sample_component(tex) },
                offset_channels: offset.map_or(0, |def| def.shape().0),
                // SAFETY: The borrowed shader retains the packed stage tag.
                fragment: unsafe { pectin_nir_stage(self.shader_ptr()) == 4 },
            }
        })
    }
}

#[cfg(native_texture_test)]
/// # Safety
/// Supply a linked texture and its replacement or an image store with
/// no result. The caller relinquishes this instruction after removal.
pub(super) unsafe fn remove(instruction: Ptr, result: Option<Def<'_>>) {
    // SAFETY: Only texture probes supply a value. Store instructions have
    // no definition. Mesa owns every link and detaches the consumed node.
    unsafe {
        if let Some(value) = result {
            let tex = instruction.cast::<TextureInstruction>();
            nir_def_rewrite_uses((&raw mut (*tex).definition).cast(), value);
        }
        nir_instr_remove_v(instruction);
    }
}
