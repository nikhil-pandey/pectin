//! Scoped access to Mesa control flow and shader optimization passes.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{
    Def, PhantomData,
    builder::{Cursor, Node as Link, ShaderPrefix, State, pectin_air_inline_start_block},
    c_void,
    instruction::{
        Header, Source, block_instructions, instructions, nir_instr_def,
        pectin_air_inline_src_is_const,
    },
    interface::pectin_air_inline_shader_get_entrypoint,
};
use core::mem::{MaybeUninit, offset_of};

#[repr(C)]
struct LoopPrefix {
    node: Link,
    _body: [MaybeUninit<u64>; 9],
    control: u32,
}

#[repr(C)]
struct Deref {
    instruction: Header,
    _definition: [MaybeUninit<u64>; 3],
    kind: u32,
    _type_and_parent: [MaybeUninit<u8>; 44],
    index: Source,
}

const _: () = {
    assert!(offset_of!(LoopPrefix, node) == 0 && offset_of!(LoopPrefix, control) == 104);
    assert!(offset_of!(Deref, instruction) == 0 && offset_of!(Deref, kind) == 56);
    assert!(offset_of!(Deref, index) == 104);
};

const DEREF: u8 = 1;
const UNDEF: u8 = 7;
const ARRAY: u32 = 1;
const FUNCTION_TEMP: u32 = 1 << 23;

type Raw = *mut c_void;

// SAFETY: air_math_abi.c uses opaque Mesa pointers and fixed-width pass
// identifiers. Each optimization is synchronous and borrows its options.
unsafe extern "C" {
    safe static pectin_air_inline_cf_node_next: unsafe extern "C" fn(Raw) -> Raw;
    safe static pectin_air_inline_if_first_then_block: unsafe extern "C" fn(Raw) -> Raw;
    safe static pectin_air_inline_if_first_else_block: unsafe extern "C" fn(Raw) -> Raw;
    safe static pectin_air_inline_loop_first_block: unsafe extern "C" fn(Raw) -> Raw;
    safe static pectin_air_inline_deref_mode_is: unsafe extern "C" fn(*mut Deref, u32) -> bool;
    safe static pectin_air_inline_before_instr: unsafe extern "C" fn(*mut Header) -> Cursor;
    safe static pectin_air_inline_builder_at: unsafe extern "C" fn(Cursor) -> State;
    safe static pectin_air_inline_def_replace: unsafe extern "C" fn(Def<'_>, Def<'_>);
    pub(super) fn pectin_air_optimize(shader: Raw, pass: Pass) -> bool;
}

#[repr(u8)]
pub(crate) enum Pass {
    Ssa,
    Scalar,
    Copy,
    Fold,
    Algebraic,
    Cse,
    Dce,
    Unroll,
    ScalarPhis,
    SplitPhis64,
    LowerInt64,
    IndirectDerefs,
    Subgroups,
    Gradients,
}

pub(crate) struct Shader(Raw);
// The independent reference walks the same list for loops, indexing and
// control flags. Only optimization may invalidate a list and it requires &mut.
#[cfg_attr(native_unroll_test, derive(Clone, Copy))]
pub(crate) struct List<'a>(Raw, PhantomData<&'a Shader>);
pub(crate) struct Loop<'a>(Raw, PhantomData<&'a Shader>);

pub(crate) enum Node<'a> {
    Block,
    IndexedArray,
    Branch(List<'a>, List<'a>),
    Loop(Loop<'a>, List<'a>),
}

impl Shader {
    pub(crate) fn body(&self) -> List<'_> {
        // SAFETY: The caller supplied an entry point. The borrow prevents
        // optimization passes from invalidating nodes during traversal.
        unsafe {
            let entry = pectin_air_inline_shader_get_entrypoint(self.0);
            List(pectin_air_inline_start_block(entry.cast()), PhantomData)
        }
    }

    pub(crate) fn optimize(&mut self, pass: Pass) -> bool {
        // SAFETY: No node handles survive this exclusive borrow.
        unsafe { pectin_air_optimize(self.0, pass) }
    }

    pub(crate) fn optimize_for_unroll(&mut self, pass: Pass, limit: u32) -> bool {
        // SAFETY: The shader is exclusive. Each cleanup or loop pass reads
        // its options synchronously. Restore the original pointer before the
        // temporary copy leaves the stack.
        unsafe {
            let shader = self.0.cast::<ShaderPrefix>();
            let saved = (*shader).options;
            let mut more = *saved;
            more.max_unroll_iterations = limit;
            (*shader).options = &raw const more;
            let progress = self.optimize(pass);
            (*shader).options = saved;
            progress
        }
    }

    pub(crate) fn zero_undef64(&mut self) {
        // SAFETY: The exclusive borrow prevents other uses of definitions
        // while Mesa replaces them with constants of the same shape.
        unsafe {
            for instruction in instructions(self.0) {
                if (*instruction).kind != UNDEF {
                    continue;
                }
                let value = Def(nir_instr_def(instruction), PhantomData);
                if value.bits() == 64 {
                    let cursor = pectin_air_inline_before_instr(instruction);
                    let mut builder = pectin_air_inline_builder_at(cursor);
                    let zero = builder.borrow().imm_zero(value.components(), 64);
                    pectin_air_inline_def_replace(value, zero);
                }
            }
        }
    }

    pub(crate) fn has_64bit_defs(&self) -> bool {
        let mut found = false;
        // SAFETY: Mesa returns the instruction's only definition or null
        // for calls, jumps and intrinsics without a destination.
        unsafe {
            for instruction in instructions(self.0) {
                let raw = nir_instr_def(instruction);
                found |= !raw.is_null() && Def(raw, PhantomData).bits() == 64;
            }
        }
        found
    }
}

impl<'a> Iterator for List<'a> {
    type Item = Node<'a>;

    fn next(&mut self) -> Option<Node<'a>> {
        let current = self.0;
        if current.is_null() {
            return None;
        }
        // SAFETY: Each child list starts with a block. The shader borrow
        // keeps these links stable while the caller inspects loop contents.
        unsafe {
            self.0 = pectin_air_inline_cf_node_next(current);
            Some(match (*current.cast::<Link>()).kind {
                1 => Node::Branch(
                    List(pectin_air_inline_if_first_then_block(current), PhantomData),
                    List(pectin_air_inline_if_first_else_block(current), PhantomData),
                ),
                2 => Node::Loop(
                    Loop(current, PhantomData),
                    List(pectin_air_inline_loop_first_block(current), PhantomData),
                ),
                0 if block_instructions(current).any(|instruction| {
                    if (*instruction).kind != DEREF {
                        return false;
                    }
                    let deref = instruction.cast::<Deref>();
                    (*deref).kind == ARRAY
                        && pectin_air_inline_deref_mode_is(deref, FUNCTION_TEMP)
                        && !pectin_air_inline_src_is_const((*deref).index)
                }) =>
                {
                    Node::IndexedArray
                }
                _ => Node::Block,
            })
        }
    }
}

impl Loop<'_> {
    pub(crate) fn allow_unroll(self, allow: bool) {
        // SAFETY: Constructed only for a loop. Writing the scalar hint
        // preserves the lists and cannot invalidate another handle.
        unsafe { (*self.0.cast::<LoopPrefix>()).control = if allow { 0 } else { 2 } }
    }
}

#[cfg(native_unroll_test)]
mod reference;
#[cfg(native_unordered_test)]
mod unordered;
#[cfg(native_unroll_test)]
mod workload;

/// # Safety
/// The caller supplies an exclusive shader with a finished CFG, a live
/// compiler configuration and no outstanding borrows of its definitions.
pub(crate) unsafe fn finish(
    shader: Raw,
    compute: bool,
    private_arrays: bool,
    subgroups: bool,
    int64: bool,
    gradients: bool,
) -> bool {
    crate::air2nir::finish(
        &mut Shader(shader),
        compute,
        private_arrays,
        subgroups,
        int64,
        gradients,
    )
}
