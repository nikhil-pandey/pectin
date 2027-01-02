//! Texture-related intrinsics from mfcs_tmu.h at 64b03c05.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h,nir_intrinsics_indices_h.py}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! Generated index accessors © 2018 Red Hat, © 2020 Valve Corporation.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
use super::{Alu, Def, Intrinsic, Kind, Ptr, Shape, Write};
use crate::sampling_nir::instruction;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

#[repr(C)]
#[derive(Clone, Copy)]
struct Source {
    _links: [MaybeUninit<u64>; 3],
    value: Ptr,
}

#[repr(C)]
struct Header {
    _instr: [MaybeUninit<u64>; 4],
    definition: [MaybeUninit<u64>; 3],
    operation: u32,
    _indices_and_name: [MaybeUninit<u8>; 52],
    sources: [Source; 0],
}

const _: () = {
    assert!(size_of::<Source>() == 32 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, value) == 24);
    assert!(size_of::<Header>() == 112 && align_of::<Header>() == 8);
    assert!(offset_of!(Header, definition) == 32 && offset_of!(Header, operation) == 56);
    assert!(offset_of!(Header, sources) == 112);
};

// SAFETY: compiler_abi.c checks the layouts, exports the actual generated
// intrinsic identifiers and takes the addresses of Mesa's inline operations.
unsafe extern "C" {
    safe static pectin_texture_load_ubo: u32;
    safe static pectin_texture_load_workgroup_size: u32;
    safe static pectin_texture_image_store: u32;
    safe static pectin_sample_inline_src_is_const: unsafe extern "C" fn(Source) -> bool;
    safe static pectin_sample_inline_src_as_uint: unsafe extern "C" fn(Source) -> u64;
    safe static pectin_sample_inline_intrinsic_image_dim: unsafe extern "C" fn(Ptr) -> u32;
    safe static pectin_sample_inline_intrinsic_image_array: unsafe extern "C" fn(Ptr) -> bool;
    safe static pectin_sample_inline_intrinsic_src_type: unsafe extern "C" fn(Ptr) -> u8;
    safe static pectin_sample_inline_alu_type_get_base_type: unsafe extern "C" fn(u8) -> u8;
}

impl Intrinsic {
    /// # Safety
    /// The instruction must be an initialized intrinsic in the current
    /// shader with all sources required by its generated operation.
    pub(super) unsafe fn project(instr: Ptr, render: bool) -> Option<Self> {
        let header = instr.cast::<Header>();
        // SAFETY: The caller supplies an intrinsic. Only the matching
        // operation reads a destination or indexes its flexible sources.
        unsafe {
            let sources = instr.byte_add(size_of::<Header>()).cast::<Source>();
            let mut input = Self {
                instr,
                slot: 0,
                offset: 0,
                shape: Shape {
                    components: 0,
                    bits: 0,
                },
                kind: Kind::Store,
            };
            let op = (*header).operation;
            if op == pectin_texture_image_store {
                // Render writes and deferred subpass stores have no constant SSBO slot.
                if !render {
                    if pectin_sample_inline_intrinsic_image_dim(instr) == 9 {
                        input.kind = Kind::Subpass;
                    } else {
                        input.slot = pectin_sample_inline_src_as_uint(*sources);
                    }
                }
                return Some(input);
            }
            if op == pectin_texture_load_ubo {
                let index = *sources;
                let offset = *sources.add(1);
                if !pectin_sample_inline_src_is_const(index)
                    || !pectin_sample_inline_src_is_const(offset)
                {
                    return None;
                }
                input.kind = Kind::Ubo;
                input.slot = pectin_sample_inline_src_as_uint(index);
                input.offset = pectin_sample_inline_src_as_uint(offset);
            } else if op == pectin_texture_load_workgroup_size {
                input.kind = Kind::Workgroup;
            } else {
                return None;
            }
            let def = Def(
                NonNull::new((&raw mut (*header).definition).cast()).unwrap(),
                PhantomData,
            );
            let (components, bits) = def.shape();
            input.shape = Shape { components, bits };
            Some(input)
        }
    }

    /// # Safety
    /// Supply a linked ordinary image store with five live operands. Retain
    /// it until its replacement has been emitted into this function.
    pub(super) unsafe fn write<'a>(&self, b: Alu<'a>) -> Write<'a> {
        let instr = self.instr;
        // SAFETY: The active builder has exclusive access to this linked
        // store, including its coordinate, value and LOD sources.
        unsafe {
            b.before(instr);
            let sources = instr.byte_add(size_of::<Header>()).cast::<Source>();
            let operand = |i| Def(NonNull::new((*sources.add(i)).value).unwrap(), PhantomData);
            let value: Def<'a> = operand(3);
            let ty = pectin_sample_inline_intrinsic_src_type(instr);
            Write {
                coord: operand(1),
                lod: operand(4),
                value,
                bits: value.shape().1,
                dimension: pectin_sample_inline_intrinsic_image_dim(instr),
                base: pectin_sample_inline_alu_type_get_base_type(ty).into(),
                array: pectin_sample_inline_intrinsic_image_array(instr),
            }
        }
    }

    /// # Safety
    /// The linked intrinsic's definition must match the selected width.
    /// Consume the original after inserting its replacement.
    pub(super) unsafe fn dimensions(&self, b: Alu<'_>, size: &[u32]) {
        // SAFETY: The caller checked the destination shape before replacement.
        unsafe {
            b.before(self.instr);
            let value = match *size {
                [x, y] => b.imm_ivec2(x as i32, y as i32),
                [x, y, z] => b.imm_ivec3(x as i32, y as i32, z as i32),
                _ => unreachable!("invalid texture dimension count"),
            };
            instruction::remove(self.instr, Some(value));
        }
    }
}
