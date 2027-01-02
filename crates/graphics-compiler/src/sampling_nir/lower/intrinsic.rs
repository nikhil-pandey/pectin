//! Texture-related intrinsics from mfcs_tmu.h at 64b03c05.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h,nir_intrinsics_indices_h.py}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! Generated index accessors © 2018 Red Hat, © 2020 Valve Corporation.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
use super::{Alu, Def, Intrinsic, Kind, Ptr, Shape, Write};
use crate::sampling_nir::instruction;
use core::ffi::{CStr, c_char};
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

#[repr(C)]
struct Info {
    name: *const c_char,
    count: u8,
    _properties: [MaybeUninit<u8>; 127],
}

const _: () = {
    assert!(size_of::<Info>() == 136 && align_of::<Info>() == 8);
    assert!(offset_of!(Info, name) == 0 && offset_of!(Info, count) == 8);
    assert!(size_of::<Source>() == 32 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, value) == 24);
    assert!(size_of::<Header>() == 112 && align_of::<Header>() == 8);
    assert!(offset_of!(Header, definition) == 32 && offset_of!(Header, operation) == 56);
    assert!(offset_of!(Header, sources) == 112);
};

// SAFETY: compiler_abi.c checks the layouts, exports the actual generated
// intrinsic identifiers and takes the addresses of Mesa's inline operations.
unsafe extern "C" {
    static nir_intrinsic_infos: [Info; 965];
    safe static pectin_sample_inline_intrinsic_write_mask: unsafe extern "C" fn(Ptr) -> u32;
    safe static pectin_sample_inline_intrinsic_get_var: unsafe extern "C" fn(Ptr, u32) -> Ptr;
    safe static pectin_sample_inline_intrinsic_component: unsafe extern "C" fn(Ptr) -> u32;
    safe static pectin_texture_load_ubo: u32;
    safe static pectin_load_shared: u32;
    safe static pectin_store_shared_op: u32;
    safe static pectin_texture_load_workgroup_size: u32;
    safe static pectin_texture_image_store: u32;
    safe static pectin_sample_inline_src_is_const: unsafe extern "C" fn(Source) -> bool;
    safe static pectin_sample_inline_src_as_uint: unsafe extern "C" fn(Source) -> u64;
    safe static pectin_sample_inline_intrinsic_image_dim: unsafe extern "C" fn(Ptr) -> u32;
    safe static pectin_sample_inline_intrinsic_image_array: unsafe extern "C" fn(Ptr) -> bool;
    safe static pectin_sample_inline_intrinsic_src_type: unsafe extern "C" fn(Ptr) -> u8;
    safe static pectin_sample_inline_alu_type_get_base_type: unsafe extern "C" fn(u8) -> u8;
}

// Borrow the generated descriptor and defer reading any operand until the
// classifier selects its index. The original scan truncates constants to u32.
pub(crate) struct Inputs<'a> {
    info: &'static Info,
    instruction: Ptr,
    owner: PhantomData<&'a Source>,
}

impl<'a> Inputs<'a> {
    /// # Safety
    /// Supply an initialized, linked intrinsic. Keep every source unchanged
    /// until the last use of the returned handle.
    pub(crate) unsafe fn new(instr: Ptr) -> Self {
        // SAFETY: The generated descriptor covers each valid operation.
        // Its count gives the extent of this intrinsic's flexible array.
        unsafe {
            let operation = (*instr.cast::<Header>()).operation;
            Self {
                info: &nir_intrinsic_infos[operation as usize],
                instruction: instr,
                owner: PhantomData,
            }
        }
    }

    pub(crate) fn name(&self) -> &'static [u8] {
        if self.info.name.is_null() {
            return &[];
        }
        // SAFETY: Mesa stores static, NUL-terminated intrinsic names.
        unsafe { CStr::from_ptr(self.info.name) }.to_bytes()
    }

    pub(crate) fn raw(&self) -> Ptr {
        self.instruction
    }

    fn source_address(&self, source: u32) -> *mut Source {
        assert!(source < u32::from(self.info.count));
        // SAFETY: Mesa stores the initialized sources after this header.
        unsafe {
            self.instruction
                .byte_add(size_of::<Header>())
                .cast::<Source>()
                .add(source as usize)
        }
    }

    pub(crate) fn input_sources(&self) -> impl Iterator<Item = Ptr> {
        (0..u32::from(self.info.count)).map(|source| self.source_address(source).cast())
    }

    fn source(&self, source: u32) -> Source {
        // SAFETY: The checked operand is initialized for this intrinsic.
        unsafe { *self.source_address(source) }
    }

    #[cfg(all(native_pipeline_test, feature = "comparison"))]
    pub(crate) fn values(&self) -> impl Iterator<Item = Def<'a>> {
        (0..u32::from(self.info.count)).map(|index| self.value(index))
    }

    pub(crate) fn value(&self, source: u32) -> Def<'a> {
        Def(
            NonNull::new(self.source(source).value).expect("linked intrinsic operand"),
            PhantomData,
        )
    }

    /// # Safety
    /// Select a live result-producing intrinsic. Keep its definition
    /// linked through the last consumer of this value.
    pub(crate) unsafe fn result(&self) -> Def<'a> {
        // SAFETY: Header matches Mesa's inline intrinsic destination.
        let slot = unsafe { &raw mut (*self.instruction.cast::<Header>()).definition };
        // SAFETY: Only an intrinsic with a live destination reaches here.
        unsafe { Def::from_raw(slot.cast()).expect("intrinsic result") }
    }

    /// # Safety
    /// The first operand must be a dereference. A non-null result is
    /// borrowed from this same shader until the variable is removed.
    pub(crate) unsafe fn variable(&self) -> Ptr {
        // SAFETY: Only a checked load_deref or store_deref reaches here.
        unsafe { pectin_sample_inline_intrinsic_get_var(self.instruction, 0) }
    }

    /// # Safety
    /// Select a store operation with a write-mask index.
    pub(crate) unsafe fn write_mask(&self) -> u32 {
        // SAFETY: The generated operation supplies the requested index.
        unsafe { pectin_sample_inline_intrinsic_write_mask(self.instruction) }
    }

    /// # Safety
    /// Select an operation with a component index.
    pub(crate) unsafe fn component(&self) -> u32 {
        // SAFETY: The generated operation supplies the requested index.
        unsafe { pectin_sample_inline_intrinsic_component(self.instruction) }
    }

    pub(crate) fn shared_store(&self) -> Option<bool> {
        // SAFETY: Inputs always borrows an initialized intrinsic.
        match unsafe { (*self.instruction.cast::<Header>()).operation } {
            op if op == pectin_load_shared => Some(false),
            op if op == pectin_store_shared_op => Some(true),
            _ => None,
        }
    }

    pub(crate) fn is_flush(&self) -> bool {
        // SAFETY: Only image_store provides the image-dimension index.
        unsafe {
            (*self.instruction.cast::<Header>()).operation == pectin_texture_image_store
                && pectin_sample_inline_intrinsic_image_dim(self.instruction) == 9
        }
    }

    pub(crate) fn store_fields(&self) -> (u8, bool, bool) {
        // SAFETY: Check the generated operation before using image indices.
        // Only a noncoherent subpass store needs its descriptor inspected.
        unsafe {
            assert_eq!(
                (*self.instruction.cast::<Header>()).operation,
                pectin_texture_image_store
            );
            let dimension = pectin_sample_inline_intrinsic_image_dim(self.instruction) as u8;
            let coherent = dimension == 9
                && super::super::primitives::pectin_sample_inline_intrinsic_access(
                    self.instruction,
                ) & 1
                    != 0;
            let fixed =
                dimension == 9 && !coherent && pectin_sample_inline_src_is_const(self.source(0));
            (dimension, coherent, fixed)
        }
    }

    pub(crate) fn ubo_index(&self) -> Option<u64> {
        // SAFETY: Check the generated operation before reading any operands.
        if unsafe { (*self.instruction.cast::<Header>()).operation } != pectin_texture_load_ubo {
            return None;
        }
        self.unsigned(0)
    }

    pub(crate) fn constant_load(&self) -> Option<crate::specialization::Load> {
        let buffer = self.ubo_index()?;
        let offset = self.unsigned(1)?;
        // SAFETY: Every UBO load has a live embedded definition.
        let def = unsafe { &raw mut (*self.instruction.cast::<Header>()).definition };
        let (components, bits) = Def(NonNull::new(def.cast()).unwrap(), PhantomData).shape();
        Some(crate::specialization::Load {
            buffer,
            offset,
            bits,
            components,
        })
    }

    /// # Safety
    /// Supply a linked UBO load in this private shader. No other handle
    /// may retain its original buffer source beyond this operation.
    pub(crate) unsafe fn remap(self, b: Alu<'a>, slot: u32) {
        // SAFETY: The first source of a load is the buffer index. Mesa
        // repairs the use lists when it replaces that source.
        unsafe {
            b.before(self.instruction);
            let index = self.instruction.byte_add(size_of::<Header>());
            instruction::pectin_sample_inline_src_rewrite(index, b.imm_int(slot as i32));
        }
    }

    pub(crate) fn constant(&self, source: u32) -> Option<u32> {
        self.unsigned(source).map(|value| value as u32)
    }

    pub(crate) fn unsigned(&self, source: u32) -> Option<u64> {
        if source >= u32::from(self.info.count) {
            return None;
        }
        // SAFETY: Only a present constant source is projected as an integer.
        unsafe {
            let value = self.source(source);
            pectin_sample_inline_src_is_const(value)
                .then(|| pectin_sample_inline_src_as_uint(value))
        }
    }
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
