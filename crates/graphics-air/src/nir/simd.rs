//! Subgroup builders and the tile publication cache used during call emission.
//! Mesa 26.3.2 src/compiler/nir/nir_builder_opcodes_h.py, © 2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::{
    Builder, Def, Pred,
    builder::{Cursor, ShaderPrefix, pectin_air_inline_start_block},
    primitives::nir_build_alu2,
};
use crate::llvm::{graph::Cache, ir::flow::Block};
use core::ffi::c_void;
use core::mem::{offset_of, size_of};

#[derive(Clone, Copy)]
pub(crate) enum Reduction {
    Fadd,
    Iadd,
    Fmul,
    Imul,
    Fmin,
    Imin,
    Umin,
    Fmax,
    Imax,
    Umax,
    And,
    Or,
    Xor,
}

inline! {
    subgroup_id => load_subgroup_id() -> Def;
    num_subgroups => load_num_subgroups() -> Def;
    subgroup_size => load_subgroup_size() -> Def;
    subgroup_lane => load_subgroup_invocation() -> Def;
    local_index => load_local_invocation_index() -> Def;
    read_first_invocation(x: Def<'a>) -> Def;
    shuffle(x: Def<'a>, lane: Def<'a>) -> Def;
    shuffle_xor(x: Def<'a>, mask: Def<'a>) -> Def;
    shuffle_down(x: Def<'a>, delta: Def<'a>) -> Def;
    shuffle_up(x: Def<'a>, delta: Def<'a>) -> Def;
    replicate(x: Def<'a>, width: u32) -> Def where assert!(x.components() == 1 && matches!(width, 1..=5 | 8 | 16));
}

impl Reduction {
    fn opcode(self) -> u32 {
        // SAFETY: Each ID comes from the same generated Mesa opcode table
        // used by the corresponding scalar operation in this build.
        unsafe extern "C" {
            safe static pectin_air_op_fadd: u32;
            safe static pectin_air_op_iadd: u32;
            safe static pectin_air_op_fmul: u32;
            safe static pectin_air_op_imul: u32;
            safe static pectin_air_op_fmin: u32;
            safe static pectin_air_op_imin: u32;
            safe static pectin_air_op_umin: u32;
            safe static pectin_air_op_fmax: u32;
            safe static pectin_air_op_imax: u32;
            safe static pectin_air_op_umax: u32;
            safe static pectin_air_op_iand: u32;
            safe static pectin_air_op_ior: u32;
            safe static pectin_air_op_ixor: u32;
        }
        match self {
            Self::Fadd => pectin_air_op_fadd,
            Self::Iadd => pectin_air_op_iadd,
            Self::Fmul => pectin_air_op_fmul,
            Self::Imul => pectin_air_op_imul,
            Self::Fmin => pectin_air_op_fmin,
            Self::Imin => pectin_air_op_imin,
            Self::Umin => pectin_air_op_umin,
            Self::Fmax => pectin_air_op_fmax,
            Self::Imax => pectin_air_op_imax,
            Self::Umax => pectin_air_op_umax,
            Self::And => pectin_air_op_iand,
            Self::Or => pectin_air_op_ior,
            Self::Xor => pectin_air_op_ixor,
        }
    }
}

indices!(Scan, 8, reduction_op: u32 => 4);
indices!(Reduce, 12, reduction_op: u32 => 4, cluster_size: u32 => 8);
indices!(BarrierIndices, 20, execution_scope: u32 => 4, memory_scope: u32 => 8,
    memory_semantics: u32 => 12, memory_modes: u32 => 16);

pub(crate) enum Barrier {
    Subgroup,
    Workgroup,
    Shared,
}

const NONE: u32 = 0;
const SUBGROUP: u32 = 2;
const WORKGROUP: u32 = 4;
const ACQUIRE_RELEASE: u32 = 3;
const SHARED: u32 = 1 << 24;
const SSBO: u32 = 1 << 9;

// SAFETY: air_math_abi.c checks the by-value indices and publishes the
// pinned inline addresses. Each call operates on one live shader.
unsafe extern "C" {
    safe static pectin_air_build_barrier:
        unsafe extern "C" fn(Builder<'_>, BarrierIndices) -> *mut c_void;
    safe static pectin_air_inline_after_instr_and_phis: unsafe extern "C" fn(*mut c_void) -> Cursor;
    safe static pectin_air_build_reduce:
        for<'a> unsafe extern "C" fn(Builder<'a>, Def<'a>, Reduce) -> Def<'a>;
    safe static pectin_air_build_inclusive_scan:
        for<'a> unsafe extern "C" fn(Builder<'a>, Def<'a>, Scan) -> Def<'a>;
    safe static pectin_air_build_exclusive_scan:
        for<'a> unsafe extern "C" fn(Builder<'a>, Def<'a>, Scan) -> Def<'a>;
}

inline! {
    elect_bit => elect(bits: u32) -> Pred where assert_eq!(bits, 1);
    any_bit => vote_any(bits: u32, value: Def<'a>) -> Pred where assert_eq!(bits, 1);
    all_bits => vote_all(bits: u32, value: Def<'a>) -> Pred where assert_eq!(bits, 1);
    ballot_word => ballot(width: u32, bits: u32, value: Def<'a>) -> Def where assert_eq!((width, bits), (1, 32));
}

impl<'a> Builder<'a> {
    pub(crate) fn elect(self) -> Pred<'a> {
        self.elect_bit(1)
    }

    pub(crate) fn vote_any(self, value: Def<'a>) -> Pred<'a> {
        self.any_bit(1, value)
    }

    pub(crate) fn vote_all(self, value: Def<'a>) -> Pred<'a> {
        self.all_bits(1, value)
    }

    pub(crate) fn ballot(self, value: Def<'a>) -> Def<'a> {
        self.ballot_word(1, 32, value)
    }

    pub(crate) fn reduce(self, x: Def<'a>, op: Reduction, cluster: u32) -> Def<'a> {
        let indices = Reduce {
            reduction_op: op.opcode(),
            cluster_size: cluster,
            ..Reduce::default()
        };
        // SAFETY: Mesa copies the operation and cluster width into this shader.
        let result = unsafe { pectin_air_build_reduce(self, x, indices) };
        assert!(!result.0.is_null());
        result
    }

    pub(crate) fn inclusive_scan(self, x: Def<'a>, op: Reduction) -> Def<'a> {
        let indices = Scan {
            reduction_op: op.opcode(),
            ..Scan::default()
        };
        // SAFETY: This source belongs to the builder's live shader.
        let result = unsafe { pectin_air_build_inclusive_scan(self, x, indices) };
        assert!(!result.0.is_null());
        result
    }

    pub(crate) fn exclusive_scan(self, x: Def<'a>, op: Reduction) -> Def<'a> {
        let indices = Scan {
            reduction_op: op.opcode(),
            ..Scan::default()
        };
        // SAFETY: This source belongs to the builder's live shader.
        let result = unsafe { pectin_air_build_exclusive_scan(self, x, indices) };
        assert!(!result.0.is_null());
        result
    }

    pub(crate) fn combine(self, op: Reduction, left: Def<'a>, right: Def<'a>) -> Def<'a> {
        // SAFETY: All reduction operations are binary, and both operands
        // belong to this builder.
        let result = unsafe { nir_build_alu2(self.0, op.opcode(), left.0, right.0) };
        assert!(!result.is_null());
        Def(result, self.1)
    }

    fn emit_barrier(self, execution_scope: u32, memory_scope: u32, memory_modes: u32) {
        let indices = BarrierIndices {
            execution_scope,
            memory_scope,
            memory_semantics: ACQUIRE_RELEASE,
            memory_modes,
            ..BarrierIndices::default()
        };
        // SAFETY: All four configurations use checked Mesa scopes and modes.
        unsafe { pectin_air_build_barrier(self, indices) };
    }

    pub(crate) fn barrier(self, scope: Barrier) {
        match scope {
            Barrier::Subgroup => self.emit_barrier(NONE, SUBGROUP, SHARED | SSBO),
            Barrier::Workgroup => self.emit_barrier(WORKGROUP, WORKGROUP, SHARED | SSBO),
            Barrier::Shared => self.emit_barrier(WORKGROUP, WORKGROUP, SHARED),
        }
    }

    pub(crate) fn workgroup_fence(self) {
        self.emit_barrier(NONE, WORKGROUP, SHARED | SSBO);
    }

    pub(crate) fn shared_size(self) -> u32 {
        // SAFETY: The builder owns the shader's mutable info record.
        unsafe { (*self.shader_ptr().cast::<ShaderPrefix>()).shared_size }
    }

    pub(crate) fn set_shared_size(self, size: u32) {
        // SAFETY: As above. This sets only a byte count, not a host allocation.
        unsafe { (*self.shader_ptr().cast::<ShaderPrefix>()).shared_size = size }
    }

    pub(crate) fn in_entry(self, value: Def<'a>) -> bool {
        // SAFETY: The definition belongs to this live function.
        unsafe { value.block() == pectin_air_inline_start_block((*self.state()).implementation) }
    }

    pub(crate) fn after_def(self, value: Def<'a>, emit: impl FnOnce()) {
        // SAFETY: The value belongs to this shader. Keep any leading
        // phi instructions together when choosing the insertion position.
        let saved = unsafe {
            let saved = (*self.state()).cursor;
            (*self.state()).cursor = pectin_air_inline_after_instr_and_phis(value.instruction());
            saved
        };
        emit();
        // SAFETY: Emission only inserts instructions. The saved cursor is
        // still valid in the same function.
        unsafe { (*self.state()).cursor = saved };
    }
}

#[derive(Default)]
#[repr(C)]
struct Publication {
    def: *mut c_void,
    offset: u32,
    is_float: bool,
}

#[derive(Default)]
#[repr(C)]
pub(super) struct State {
    uniform_args: u64,
    scratch: u32,
    count: u32,
    published: [Publication; 16],
}

impl State {
    pub(super) fn new(uniform_args: u64) -> Self {
        Self {
            uniform_args,
            ..Self::default()
        }
    }
}

const _: () = {
    assert!(size_of::<Publication>() == 16 && align_of::<Publication>() == 8);
    assert!(offset_of!(Publication, offset) == 8 && offset_of!(Publication, is_float) == 12);
    assert!(size_of::<State>() == 272 && align_of::<State>() == 8);
    assert!(offset_of!(State, scratch) == 8 && offset_of!(State, count) == 12);
    assert!(offset_of!(State, published) == 16);
};

pub(super) enum Blocks<'a> {
    Native(&'a Cache),
    #[cfg(native_reflection_test)]
    Fixture(Builder<'a>, [Option<Block<'a>>; 4]),
}

pub(crate) struct Tile<'a, 's> {
    pub(super) state: &'s mut State,
    pub(super) blocks: Blocks<'a>,
}

#[cfg(native_reflection_test)]
impl State {
    pub(super) fn fixture(uniform_args: u64, scratch: u32) -> Self {
        Self {
            uniform_args,
            scratch,
            ..Self::default()
        }
    }

    pub(super) fn fixture_publications(
        &self,
        args: &[Def<'_>],
    ) -> std::vec::Vec<(u32, bool, [bool; 4])> {
        self.published[..self.count as usize]
            .iter()
            .map(|p| {
                let aliases = core::array::from_fn(|i| {
                    p.def == args.get(i).map_or(core::ptr::null_mut(), |arg| arg.0)
                });
                (p.offset, p.is_float, aliases)
            })
            .collect()
    }

    pub(super) fn scratch_bytes(&self) -> u32 {
        self.scratch
    }
}

impl<'a> Tile<'a, '_> {
    pub(crate) fn uniform_args(&self) -> u64 {
        self.state.uniform_args
    }

    pub(crate) fn scratch(&mut self) -> &mut u32 {
        &mut self.state.scratch
    }

    pub(crate) fn lookup(&self, value: Def<'a>, is_float: bool) -> Option<u32> {
        self.state
            .published
            .iter()
            .take(self.state.count as usize)
            .find(|p| p.def == value.0 && p.is_float == is_float)
            .map(|p| p.offset)
    }

    pub(crate) fn remember(&mut self, value: Def<'a>, offset: u32, is_float: bool) {
        if let Some(slot) = self.state.published.get_mut(self.state.count as usize) {
            *slot = Publication {
                def: value.0,
                offset,
                is_float,
            };
            self.state.count += 1;
        }
    }

    pub(crate) fn same_block(&self, block: Block<'a>, value: Def<'a>) -> bool {
        match &self.blocks {
            Blocks::Native(cache) => cache.same_block(block.as_ptr(), value),
            #[cfg(native_reflection_test)]
            Blocks::Fixture(b, mapped) => mapped.contains(&Some(block)) && b.in_entry(value),
        }
    }
}
