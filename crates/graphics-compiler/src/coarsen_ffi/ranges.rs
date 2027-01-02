//! Workgroup ranges from graphics/compiler/mfcs_coarsen.h at 4909a049.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h,nir_control_flow.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! Control-flow list ABI © 2014 Intel Corporation. Author Connor Abbott.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.

use super::{
    Builder, Ctx, Def, Flow, If, Site,
    analysis::Cursor as State,
    edges::{Control, abort},
    nodes::{pectin_sample_inline_cf_node_next, pectin_sample_inline_if_first_then_block},
};
use crate::nir_ffi::pectin_sample_inline_instr_next;
use crate::sampling_nir::{
    imageblock::{nir_pop_if, nir_push_if},
    instruction::{
        self, Body, Cursor, nir_cf_extract, nir_cf_reinsert, pectin_sample_inline_before_impl,
        pectin_sample_inline_before_instr, pectin_sample_inline_builder_at,
    },
};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::MaybeUninit;
use core::ptr::NonNull;
use pectin_graphics_v3d::compiler::Builder as NirBuilder;

type Ptr = *mut c_void;

// SAFETY: Mesa's inline cursors operate on linked instructions, blocks
// and branches. compiler_abi.c checks their shared headers and cursor size.
unsafe extern "C" {
    pub(super) safe static pectin_sample_inline_before_cf_node: unsafe extern "C" fn(Ptr) -> Cursor;
    pub(super) safe static pectin_sample_inline_after_instr: unsafe extern "C" fn(Ptr) -> Cursor;
    safe static pectin_sample_inline_after_cf_node: unsafe extern "C" fn(Ptr) -> Cursor;
    pub(super) safe static pectin_sample_inline_after_phis: unsafe extern "C" fn(Ptr) -> Cursor;
}

impl Site<'_> {
    /// # Safety
    /// Keep the site and its containing list linked until the last use
    /// of this block. Extracting even another range may split the block.
    unsafe fn owner(self) -> *mut Control {
        if let Some(instr) = self.instr {
            // SAFETY: Membership is checked before reading the block.
            unsafe { instr.block() }
        } else {
            self.node.expect("control node").0.cast().as_ptr()
        }
    }

    /// # Safety
    /// Retain this site at its current position until insertion.
    unsafe fn before(self) -> Cursor {
        // SAFETY: The tag selects the matching Mesa cursor helper.
        unsafe {
            match self.instr {
                Some(instr) => pectin_sample_inline_before_instr(instr.attached().0.as_ptr()),
                None => {
                    pectin_sample_inline_before_cf_node(self.node.expect("control node").0.as_ptr())
                }
            }
        }
    }

    /// # Safety
    /// Supply a live first node and the retained endpoint. The two
    /// sibling lists of an if have the same parent, so follow the links.
    unsafe fn check_range(self, mut first: *mut Control) {
        // SAFETY: No graph edits occur while following the current list.
        unsafe {
            let end = self.owner();
            while !first.is_null() {
                if first == end {
                    return;
                }
                first = pectin_sample_inline_cf_node_next(first);
            }
        }
        abort();
    }
}

impl<'a> Flow<'a> {
    /// # Safety
    /// Own this branch exclusively. The entire prefix must precede stop
    /// in its then list and all uses must move with the prefix.
    pub(super) unsafe fn split(self, stop: Site<'a>) -> Self {
        let mut prefix = MaybeUninit::<Body>::uninit();
        // SAFETY: Recheck the branch tag and list before extraction. Keep
        // the temporary list stationary and reuse the original predicate.
        unsafe {
            let node = self.0.as_ptr();
            if (*node.cast::<Control>()).kind != 1 {
                abort();
            }
            let first = pectin_sample_inline_if_first_then_block(node);
            stop.check_range(first.cast());
            nir_cf_extract(
                prefix.as_mut_ptr(),
                pectin_sample_inline_before_cf_node(first),
                stop.before(),
            );
            let mut builder =
                pectin_sample_inline_builder_at(pectin_sample_inline_before_cf_node(node));
            let raw = (&raw mut builder).cast();
            let copy = nir_push_if(raw, self.condition().predicate());
            nir_cf_reinsert(prefix.as_mut_ptr(), instruction::builder_cursor(raw));
            nir_pop_if(raw, core::ptr::null_mut());
            Flow(NonNull::new(copy).expect("split conditional"), PhantomData)
        }
    }
}

impl<'a> Ctx<'a> {
    /// # Safety
    /// Supply a fresh or expired builder slot in this stationary context
    /// and a valid insertion point in its implementation.
    unsafe fn initialize(self, slot: *mut MaybeUninit<NirBuilder>, cursor: Cursor) -> Builder<'a> {
        // SAFETY: No older cursor in this slot will be used again.
        unsafe { slot.write(MaybeUninit::new(pectin_sample_inline_builder_at(cursor))) };
        Builder(
            NonNull::new(slot).expect("builder slot").cast(),
            PhantomData,
        )
    }

    /// # Safety
    /// Place a temporary cursor only after the previous scratch builder
    /// has expired. Retain this position until its last emission.
    pub(super) unsafe fn scratch(self, location: Cursor) -> Builder<'a> {
        let state = self.0.cast::<State>().as_ptr();
        // SAFETY: at is disjoint from the active loop and entry cursors.
        unsafe { self.initialize(&raw mut (*state).at, location) }
    }

    /// # Safety
    /// The private implementation is prepared with no live scratch cursor.
    pub(super) unsafe fn at_entry(self) -> Builder<'a> {
        // SAFETY: The implementation still contains a first block.
        unsafe {
            let entry = (*self.0.cast::<State>().as_ptr()).implementation;
            self.scratch(pectin_sample_inline_before_impl(entry))
        }
    }

    /// # Safety
    /// Retain the linked site in this graph and expire any earlier scratch cursor.
    pub(super) unsafe fn at_site(self, site: Site<'a>) -> Builder<'a> {
        // SAFETY: The original list stays linked throughout positioning.
        unsafe { self.scratch(site.before()) }
    }

    /// # Safety
    /// Keep the definition live after reinsertion and expire any earlier
    /// scratch cursor before positioning this one.
    pub(super) unsafe fn after_def(self, def: Def<'a>) -> Builder<'a> {
        // SAFETY: Skip all adjacent phis before emitting a non-phi store.
        unsafe {
            let instr = def.producer();
            let raw = instr.0.as_ptr();
            self.scratch(if instruction::tag(raw) == 8 {
                pectin_sample_inline_after_phis(instr.block().cast())
            } else {
                pectin_sample_inline_after_instr(raw)
            })
        }
    }

    /// # Safety
    /// Own one nonempty range exclusively. Keep the context at its current
    /// address until the matching reinsert completes.
    pub(super) unsafe fn extract(self, first: Site<'a>, last: Site<'a>) -> Builder<'a> {
        let state = self.0.cast::<State>().as_ptr();
        // SAFETY: Confirm list membership and order, even if both endpoints
        // are in a single basic block. No block identity survives extraction.
        unsafe {
            if (*state).pending {
                abort();
            }
            last.check_range(first.owner());
            if let (Some(begin), Some(end)) = (first.instr, last.instr)
                && begin.block() == end.block()
            {
                let mut current = begin.0.as_ptr();
                while current != end.0.as_ptr() {
                    current = pectin_sample_inline_instr_next(current);
                    if current.is_null() {
                        abort();
                    }
                }
            }
            (*state).pending = true;
            let end = match last.instr {
                Some(instr) => pectin_sample_inline_after_instr(instr.0.as_ptr()),
                None => {
                    pectin_sample_inline_after_cf_node(last.node.expect("control node").0.as_ptr())
                }
            };
            let gap = nir_cf_extract((&raw mut (*state).extracted).cast(), first.before(), end);
            self.initialize(&raw mut (*state).body, gap)
        }
    }

    /// # Safety
    /// Reinsert exactly one outstanding range. The guard, if any, must
    /// enclose the current cursor and the index must dominate that range.
    pub(super) unsafe fn reinsert(self, guard: Option<If<'a>>, index: Def<'a>) -> Builder<'a> {
        let state = self.0.cast::<State>().as_ptr();
        // SAFETY: The stationary list and the loop builder belong to the
        // matching extraction. Query the new top position after all merges.
        unsafe {
            if !(*state).pending {
                abort();
            }
            let cursor = instruction::builder_cursor((&raw mut (*state).body).cast());
            nir_cf_reinsert((&raw mut (*state).extracted).cast(), cursor);
            (*state).pending = false;
            let top = match guard {
                Some(guard) => {
                    let first = pectin_sample_inline_if_first_then_block(guard.0.as_ptr());
                    pectin_sample_inline_before_cf_node(first)
                }
                None => pectin_sample_inline_after_instr(index.producer().0.as_ptr()),
            };
            self.initialize(&raw mut (*state).top, top)
        }
    }
}
