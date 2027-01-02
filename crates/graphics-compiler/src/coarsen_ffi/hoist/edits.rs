//! Imageblock guard and mailbox edits from graphics/compiler/mfcs_hoist.h
//! at 3c1e2f4d. Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! Control-flow removal uses src/compiler/nir/nir_control_flow.h.
//! Copyright © 2014 Intel Corporation. Author Connor Abbott.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
use super::{Builder, Ctx, Descriptor, Flow, Instr, Ops};
use crate::coarsen_ffi::analysis;
use crate::nir_ffi::{pectin_sample_inline_block_first_instr, pectin_sample_inline_instr_next};
use crate::sampling_nir::{
    Alu,
    instruction::{
        self, Cursor, nir_instr_remove_v, pectin_sample_inline_before_instr,
        pectin_sample_inline_builder_at,
    },
    lower::Inputs,
};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

type Ptr = *mut c_void;

#[repr(C)]
struct Control {
    _links: [MaybeUninit<u64>; 2],
    kind: u32,
    parent: *mut Control,
}

#[repr(C)]
struct Instruction {
    _links: [MaybeUninit<u64>; 2],
    block: *mut Control,
}

const _: () = {
    assert!(size_of::<Control>() == 32 && align_of::<Control>() == 8);
    assert!(offset_of!(Control, kind) == 16 && offset_of!(Control, parent) == 24);
    assert!(offset_of!(Instruction, block) == 16);
};

// SAFETY: compiler_abi.c checks the common cursor and block prefixes and
// exposes Mesa's inline control-flow operations. nir.h declares instr_move.
unsafe extern "C" {
    safe static pectin_sample_inline_before_cf_node: unsafe extern "C" fn(Ptr) -> Cursor;
    safe static pectin_sample_inline_after_cf_node_and_phis: unsafe extern "C" fn(Ptr) -> Cursor;
    safe static pectin_sample_inline_after_instr: unsafe extern "C" fn(Ptr) -> Cursor;
    safe static pectin_sample_inline_cf_node_remove: unsafe extern "C" fn(Ptr);
    fn nir_instr_move(cursor: Cursor, instr: Ptr) -> bool;
}

/// # Safety
/// Keep the instruction, its definition and its entire use list linked
/// and unchanged throughout this check.
pub(super) unsafe fn block_local<'a>(ops: &Ops<'a>, instr: Instr<'a>) -> bool {
    // SAFETY: The workgroup reader checks membership before returning a
    // definition. Each advance consumes the previous edge of this same list.
    unsafe {
        let Some(def) = (ops.def)(instr) else {
            return true;
        };
        let block = (*instr.0.cast::<Instruction>().as_ptr()).block;
        let mut previous = None;
        let mut edge = MaybeUninit::uninit();
        while (ops.next_use)(def, previous, &mut edge) {
            let edge = edge.assume_init_read();
            let Some(owner) = edge.site.instr() else {
                return false;
            };
            if (*owner.0.cast::<Instruction>().as_ptr()).block != block {
                return false;
            }
            previous = Some(edge.src);
        }
        true
    }
}

/// # Safety
/// Retain a linked store with all five operands until the final read.
unsafe fn store<'a>(flush: Instr<'a>) -> Inputs<'a> {
    // SAFETY: The workgroup instruction reader checks both list links.
    // Only a subpass image store can provide the deferred operands.
    unsafe {
        let fields = (analysis::workgroup().0.instruction)(flush);
        assert_eq!(fields.ty, instruction::INTRINSIC);
        let inputs = Inputs::new(flush.0.as_ptr());
        assert!(inputs.is_flush());
        inputs
    }
}

/// # Safety
/// Borrow a fixed-slot subpass store. The graph must retain its sources
/// until all mailbox writes using the descriptor have been emitted.
pub(super) unsafe fn descriptor<'a>(flush: Instr<'a>) -> Descriptor<'a> {
    // SAFETY: The caller owns the attached subpass store.
    let inputs = unsafe { store(flush) };
    Descriptor {
        slot: inputs.constant(0).expect("constant imageblock slot"),
        dst: inputs.value(1),
        member: inputs.value(2),
        origin: inputs.value(3),
        lod: inputs.value(4),
        format: inputs.subpass_format(),
    }
}

/// # Safety
/// The insertion point belongs to the current compute implementation.
unsafe fn barrier(cursor: Cursor) {
    // SAFETY: The local builder lives until the single emission is complete.
    unsafe {
        let mut builder = pectin_sample_inline_builder_at(cursor);
        Alu::borrow(&mut builder).shared_barrier(true);
    }
}

/// # Safety
/// Own the current shader exclusively. An unwrapped branch must contain
/// only the flush and pure local instructions with no escaping uses.
pub(super) unsafe fn promote(flush: Instr<'_>, guard: Option<Flow<'_>>, before: bool, after: bool) {
    // SAFETY: Validate the live store before changing the surrounding graph.
    // The parent and block are no longer consulted after guard removal.
    unsafe {
        store(flush);
        let instr = flush.0.as_ptr();
        if let Some(guard) = guard {
            let block = (*instr.cast::<Instruction>()).block;
            let node = guard.0.cast::<Control>().as_ptr();
            assert_eq!((*block).parent, node);
            assert_eq!((*node).kind, 1);
            let cursor = pectin_sample_inline_before_cf_node(node.cast());
            let mut current = pectin_sample_inline_block_first_instr(block.cast());
            while !current.is_null() {
                let next = pectin_sample_inline_instr_next(current);
                nir_instr_move(cursor, current);
                current = next;
            }
            pectin_sample_inline_cf_node_remove(node.cast());
        }
        if before {
            barrier(pectin_sample_inline_before_instr(instr));
        }
        store(flush).mark_coherent();
        if after {
            barrier(pectin_sample_inline_after_instr(instr));
        }
    }
}

/// # Safety
/// The descriptor writes must precede this fixed-slot store in the
/// live branch. Release every previous builder before reusing its slot.
pub(super) unsafe fn after_guard<'a>(
    ctx: Ctx<'a>,
    guard: Flow<'a>,
    flush: Instr<'a>,
) -> Builder<'a> {
    // SAFETY: Remove the original exactly once and position the new cursor
    // after all merge phis, preserving their relationship to the branch.
    unsafe {
        assert!(store(flush).constant(0).is_some());
        let node = guard.0.as_ptr();
        assert_eq!((*node.cast::<Control>()).kind, 1);
        nir_instr_remove_v(flush.0.as_ptr());
        let location = pectin_sample_inline_after_cf_node_and_phis(node);
        let job = ctx.0.cast::<analysis::Cursor>().as_ptr();
        let at = (&raw mut (*job).at).cast::<pectin_graphics_v3d::compiler::Builder>();
        at.write(pectin_sample_inline_builder_at(location));
        Builder(
            NonNull::new(at).expect("workgroup builder").cast(),
            PhantomData,
        )
    }
}
