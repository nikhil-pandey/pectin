//! Instruction fields and sibling lists from graphics/compiler/mfcs_coarsen.h at 175d7bb3.
//! Mesa 26.3.2 src/compiler/nir/nir.h, Copyright © 2014 Connor Abbott.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
use super::{
    Ctx, Fields, Flow, Instr, Site,
    analysis::{Cursor, Mode},
    edges::{Control, Operand},
};
use crate::nir_ffi::{
    pectin_sample_inline_block_first_instr, pectin_sample_inline_instr_next,
    pectin_sample_inline_start_block,
};
use crate::sampling_nir::{instruction, lower::Inputs};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

type Ptr = *mut c_void;

#[repr(C)]
pub(super) struct Jump {
    _instruction: [MaybeUninit<u64>; 4],
    pub(super) kind: u32,
    pub(super) condition: MaybeUninit<Operand>,
}

#[repr(C)]
struct Loop {
    node: Control,
    _body_and_options: [MaybeUninit<u8>; 79],
    divergent_break: bool,
}

const _: () = {
    assert!(offset_of!(Jump, kind) == 32 && offset_of!(Jump, condition) == 40);
    assert!(offset_of!(Loop, node) == 0 && offset_of!(Loop, divergent_break) == 111);
};

// SAFETY: compiler_abi.c checks the offsets, tags and common control
// prefix and exports the addresses of Mesa's inline list operations.
unsafe extern "C" {
    pub(super) fn nir_instr_move(cursor: instruction::Cursor, instr: Ptr) -> bool;
    pub(super) safe static pectin_sample_inline_cf_node_next:
        unsafe extern "C" fn(*mut Control) -> *mut Control;
    pub(super) safe static pectin_sample_inline_if_first_then_block:
        unsafe extern "C" fn(Ptr) -> Ptr;
    safe static pectin_sample_inline_if_first_else_block: unsafe extern "C" fn(Ptr) -> Ptr;
    pub(super) safe static pectin_sample_inline_loop_first_block: unsafe extern "C" fn(Ptr) -> Ptr;
    safe static pectin_sample_inline_intrinsic_execution_scope: unsafe extern "C" fn(Ptr) -> u32;
}

impl Instr<'_> {
    /// # Safety
    /// Keep the original instruction and its sources allocated throughout
    /// the read. Only attached instructions can supply live metadata.
    pub(super) unsafe fn fields(self) -> Fields {
        // SAFETY: The checked type selects the concrete instruction layout
        // and each generated intrinsic index is read only for its own opcode.
        unsafe {
            let raw = self.attached().0.as_ptr();
            let mut fields = Fields {
                ty: instruction::tag(raw),
                ..Fields::default()
            };
            match fields.ty {
                6 => fields.jump = (*raw.cast::<Jump>()).kind as u8,
                instruction::INTRINSIC => {
                    let inputs = Inputs::new(raw);
                    fields.name = inputs.name();
                    match fields.name {
                        b"barrier" => {
                            fields.scope = pectin_sample_inline_intrinsic_execution_scope(raw) as u8
                        }
                        b"image_store" => {
                            (fields.dimension, fields.coherent, fields.fixed) =
                                inputs.store_fields();
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            fields
        }
    }
}

/// # Safety
/// The entry point or parent must supply a complete, immutable control
/// list through the final advance. No retained site identifies a block,
/// because extracting a range can merge or split those blocks.
pub(super) unsafe fn sites<'a>(
    ctx: Ctx<'a>,
    parent: Option<Flow<'a>>,
    alternate: bool,
) -> impl Iterator<Item = (Site<'a>, Fields)> {
    // SAFETY: Every structured list starts at a block. Select the list
    // matching the actual parent and read metadata only in its scan mode.
    unsafe {
        let cursor = ctx.0.cast::<Cursor>().as_ptr();
        let divergence = matches!((*cursor).mode, Mode::Divergence);
        let barriers = matches!((*cursor).mode, Mode::Barriers);
        let first = match parent {
            None => pectin_sample_inline_start_block((*cursor).implementation),
            Some(parent) => {
                let raw = parent.0.as_ptr();
                match (*raw.cast::<Control>()).kind {
                    2 => pectin_sample_inline_loop_first_block(raw),
                    1 if alternate => pectin_sample_inline_if_first_else_block(raw),
                    1 => pectin_sample_inline_if_first_then_block(raw),
                    _ => unreachable!("expected a loop or conditional"),
                }
            }
        };
        let mut node = first.cast::<Control>();
        let mut instruction: Ptr = core::ptr::null_mut();
        core::iter::from_fn(move || {
            loop {
                if let Some(current) = NonNull::new(instruction) {
                    instruction = pectin_sample_inline_instr_next(instruction);
                    let instr = Instr(current, PhantomData);
                    let mut fields = instr.fields();
                    fields.barriers = barriers;
                    return Some((Site::instruction(instr), fields));
                }
                let current = NonNull::new(node)?;
                node = pectin_sample_inline_cf_node_next(node);
                let ty = (*current.as_ptr()).kind as u8;
                match ty {
                    0 if !divergence => {
                        instruction =
                            pectin_sample_inline_block_first_instr(current.as_ptr().cast());
                    }
                    1 | 2 => {
                        let fields = Fields {
                            ty,
                            divergent: divergence
                                && ty == 2
                                && (*current.cast::<Loop>().as_ptr()).divergent_break,
                            ..Fields::default()
                        };
                        return Some((Site::control(Flow(current.cast(), PhantomData)), fields));
                    }
                    _ => {}
                }
            }
        })
    }
}

impl<'a> Ctx<'a> {
    /// # Safety
    /// Only move an instruction from the prepared private shader. All
    /// graph readers and insertion cursors must have expired.
    pub(super) unsafe fn hoist(self, instr: Instr<'a>) {
        // SAFETY: Check membership and independence before moving. Mesa's
        // before_impl cursor precedes the first instruction of the entry.
        unsafe {
            let fields = instr.fields();
            if !matches!(fields.ty, 5 | 7)
                && !matches!(fields.name, b"load_workgroup_id" | b"load_num_workgroups")
            {
                super::edges::abort();
            }
            let implementation = (*self.0.cast::<Cursor>().as_ptr()).implementation;
            let start = instruction::pectin_sample_inline_before_impl(implementation);
            nir_instr_move(start, instr.0.as_ptr());
        }
    }
}
