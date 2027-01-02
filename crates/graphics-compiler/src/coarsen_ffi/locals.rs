//! Local temporaries and phi lowering from graphics/compiler/mfcs_coarsen.h at 6e2c7d1b.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! src/compiler/list.h, Copyright © 2008, 2010 Intel Corporation.
//! src/compiler/glsl_types.h, Copyright © 2009 Intel Corporation.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.

use super::{
    Builder, Ctx, Def, Flow, Instr, Name, Shape, Var,
    analysis::Cursor,
    edges::{Control, abort},
    nodes::{pectin_sample_inline_cf_node_next, pectin_sample_inline_loop_first_block},
    ranges::pectin_sample_inline_after_phis,
};
use crate::nir_ffi::pectin_sample_inline_block_first_instr;
use crate::sampling_nir::{
    imageblock::{nir_local_variable_create, pectin_ib_load_var, pectin_ib_store_var},
    instruction::{self, pectin_sample_inline_builder_at},
    lower::Inputs,
};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

type Ptr = *mut c_void;

#[repr(C)]
struct Variable {
    _links: [MaybeUninit<u64>; 2],
    ty: *const c_void,
}

#[repr(C)]
struct Dereference {
    _instruction_and_def: [MaybeUninit<u64>; 7],
    kind: u32,
    _modes_and_type: [MaybeUninit<u8>; 12],
    variable: Ptr,
}

#[repr(C)]
struct Link {
    next: *mut Link,
    _previous: MaybeUninit<usize>,
}

#[repr(C)]
struct Phi {
    _instruction_and_def: [MaybeUninit<u64>; 7],
    head: Link,
    tail: Link,
}

#[repr(C)]
struct Incoming {
    node: Link,
    predecessor: Ptr,
    _source_links: [MaybeUninit<u64>; 3],
    value: Ptr,
}

const _: () = {
    assert!(offset_of!(Variable, ty) == 16);
    assert!(offset_of!(Dereference, kind) == 56 && offset_of!(Dereference, variable) == 72);
    assert!(offset_of!(Link, next) == 0 && size_of::<Link>() == 16);
    assert!(offset_of!(Phi, head) == 56 && offset_of!(Phi, tail) == 72);
    assert!(offset_of!(Incoming, node) == 0 && offset_of!(Incoming, predecessor) == 16);
    assert!(offset_of!(Incoming, value) == 48);
};

// SAFETY: compiler_abi.c checks the headers, offsets and base types and
// supplies the pinned inline helpers. Mesa owns the interned type objects.
unsafe extern "C" {
    safe static pectin_glsl_vector_type: unsafe extern "C" fn(u32, u32) -> *const c_void;
    safe static pectin_glsl_vector_elements: unsafe extern "C" fn(*const c_void) -> u32;
    safe static pectin_glsl_bit_size: unsafe extern "C" fn(*const c_void) -> u32;
    fn glsl_type_is_vector_or_scalar(ty: *const c_void) -> bool;
    safe static pectin_sample_inline_variable_is_global: unsafe extern "C" fn(Ptr) -> bool;
    safe static pectin_sample_inline_after_block_before_jump:
        unsafe extern "C" fn(Ptr) -> instruction::Cursor;
}

impl<'a> Var<'a> {
    /// # Safety
    /// The prepared implementation owns all pass-local temporaries. The
    /// supplied shape must be a checked scalar or vector layout.
    pub(super) unsafe fn create(ctx: Ctx<'a>, shape: Shape, name: Name) -> Self {
        let name = match name {
            Name::Counter => c"coarsen_k",
            Name::Phi => c"cs_phi",
            Name::PhiSlot => c"cs_phi_slot",
            Name::Slot => c"cs_slot",
        };
        let base = match shape.bits {
            1 => 14,
            8 => 8,
            16 => 10,
            64 => 12,
            _ => 0,
        };
        // SAFETY: Mesa copies the static name and retains the interned
        // vector type and variable until shader teardown.
        let variable = unsafe {
            let implementation = (*ctx.0.cast::<Cursor>().as_ptr()).implementation;
            let ty = pectin_glsl_vector_type(base, shape.components);
            nir_local_variable_create(implementation, ty, name.as_ptr())
        };
        Self(NonNull::new(variable).expect("round variable"), PhantomData)
    }

    /// # Safety
    /// Supply a retained instruction with all its operands still linked.
    pub(super) unsafe fn direct(instr: Instr<'a>) -> Option<Self> {
        // SAFETY: Only a dereference load or store has the required
        // first operand. Read the variable arm only on a direct dereference.
        unsafe {
            let raw = instr.attached().0.as_ptr();
            if instruction::tag(raw) != instruction::INTRINSIC {
                return None;
            }
            let inputs = Inputs::new(raw);
            if !matches!(inputs.name(), b"load_deref" | b"store_deref") {
                return None;
            }
            let source = inputs.value(0).producer().0.as_ptr();
            if instruction::tag(source) != 1 {
                return None;
            }
            let deref = source.cast::<Dereference>();
            if (*deref).kind != 0 {
                return None;
            }
            NonNull::new((*deref).variable).map(|v| Self(v, PhantomData))
        }
    }

    /// # Safety
    /// Retain the variable and its type table until after the access.
    unsafe fn checked_type(self) -> *const c_void {
        // SAFETY: The original variable's declaration stays live across
        // edits. Only scalar or vector function temporaries may be emitted.
        unsafe {
            let ty = (*self.0.cast::<Variable>().as_ptr()).ty;
            if pectin_sample_inline_variable_is_global(self.0.as_ptr())
                || !glsl_type_is_vector_or_scalar(ty)
            {
                abort();
            }
            ty
        }
    }

    /// # Safety
    /// The local, builder and value must belong to the same implementation.
    /// The value must dominate the cursor and the mask must cover its lanes.
    pub(super) unsafe fn store(self, builder: Ptr, value: Def<'a>, mask: u32) {
        // SAFETY: The type checks also cover all stores inserted into
        // predecessor blocks during phi lowering.
        unsafe {
            let ty = self.checked_type();
            let (components, bits) = value.shape();
            if pectin_glsl_vector_elements(ty) != u32::from(components)
                || pectin_glsl_bit_size(ty) != u32::from(bits)
            {
                abort();
            }
            pectin_ib_store_var(builder, self.0.as_ptr(), value, mask);
        }
    }

    /// # Safety
    /// Use only a live insertion point in the variable's implementation.
    pub(super) unsafe fn load(self, builder: Builder<'a>) -> Def<'a> {
        // SAFETY: Check this local before creating a load in the same shader.
        unsafe {
            self.checked_type();
            let raw = pectin_ib_load_var(builder.0.as_ptr(), self.0.as_ptr())
                .expect("round variable load");
            Def::from_raw(raw.as_ptr()).expect("load definition")
        }
    }
}

// The merge block and insertion point expire before any extraction.
// Reuse one builder after the phi run even as the run becomes empty.
pub(super) struct Phis<'a> {
    block: Ptr,
    builder: Builder<'a>,
}

impl<'a> Ctx<'a> {
    /// # Safety
    /// Hold the attached control node through this merge. No other cursor
    /// may reuse the scratch slot while processing the block.
    pub(super) unsafe fn phis(self, flow: Flow<'a>, header: bool) -> Option<Phis<'a>> {
        let node = flow.0.cast::<Control>().as_ptr();
        // SAFETY: Only a loop owns a header. For the exit merge check
        // that the following sibling exists and is a basic block.
        unsafe {
            let block = if header && (*node).kind == 2 {
                pectin_sample_inline_loop_first_block(node.cast())
            } else {
                let next = pectin_sample_inline_cf_node_next(node);
                if next.is_null() || (*next).kind != 0 {
                    return None;
                }
                next.cast()
            };
            Some(Phis {
                block,
                builder: self.scratch(pectin_sample_inline_after_phis(block)),
            })
        }
    }
}

impl<'a> Phis<'a> {
    /// # Safety
    /// Keep the merge block stationary until the current phi is consumed.
    pub(super) unsafe fn first(&self) -> Option<Def<'a>> {
        // SAFETY: Inspect only the current first instruction in this block.
        unsafe {
            let instr = NonNull::new(pectin_sample_inline_block_first_instr(self.block))?;
            if instruction::tag(instr.as_ptr()) == 8 {
                Instr(instr, PhantomData).definition()
            } else {
                None
            }
        }
    }

    /// # Safety
    /// Supply the current first phi and a fresh matching local. Predecessors
    /// must remain linked and the merge builder must still be current.
    pub(super) unsafe fn lower(&self, def: Def<'a>, var: Var<'a>) {
        // SAFETY: The phi source list stays linked while stores are emitted
        // in predecessor order. Only after the final store do we rewrite
        // the uses, then remove the original leading instruction.
        unsafe {
            if self
                .first()
                .is_none_or(|current| current.raw() != def.raw())
            {
                abort();
            }
            let phi = def.producer().0.cast::<Phi>().as_ptr();
            let mask = (1 << def.shape().0) - 1;
            let mut link = (*phi).head.next;
            let tail = &raw mut (*phi).tail;
            while link != tail {
                let src = link.cast::<Incoming>();
                let at = pectin_sample_inline_after_block_before_jump((*src).predecessor);
                let mut builder = pectin_sample_inline_builder_at(at);
                let value = Def::from_raw((*src).value).expect("incoming definition");
                var.store((&raw mut builder).cast(), value, mask);
                link = (*link).next;
            }
            let value = var.load(self.builder);
            instruction::nir_def_rewrite_uses(def.raw(), value);
            instruction::nir_instr_remove_v(phi.cast());
        }
    }
}
