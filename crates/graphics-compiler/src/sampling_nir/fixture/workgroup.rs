//! The workgroup inputs shared by the coarsening and variant comparisons.
//! Keep instruction order, including unused uniform expressions, because
//! both workloads compare complete serialized Mesa graphs.
use super::{
    Alu, Def, Fixture, Ptr, pectin_fixture_barrier, pectin_fixture_break, pectin_fixture_group_id,
    pectin_fixture_imageblock_store, pectin_fixture_local_id, pectin_fixture_local_index,
    pectin_fixture_ne_zero, pectin_fixture_phi, pectin_fixture_pop_if, pectin_fixture_push_else,
    pectin_fixture_slices,
};
use crate::coarsen_ffi::check_uniform;
use crate::sampling_nir::Pred;
use core::ptr;

// SAFETY: nir_builder.h supplies the native control-flow cursors.
// compiler_abi.c exposes inline Mesa loads, stores and local variables
// whose definitions remain live under the owning compute shader.
unsafe extern "C" {
    fn nir_push_if(b: Ptr, condition: Pred<'_>) -> Ptr;
    fn nir_push_loop(b: Ptr) -> Ptr;
    fn nir_pop_loop(b: Ptr, node: Ptr);
    fn pectin_fixture_setup(nir: Ptr, shared: u32, physical: u32);
    pub(crate) fn pectin_fixture_load_ubo<'a>(
        b: Ptr,
        width: u32,
        index: Def<'a>,
        address: Def<'a>,
        alignment: u32,
    ) -> Def<'a>;
    fn pectin_fixture_global_id<'a>(b: Ptr, bits: u32) -> Def<'a>;
    fn pectin_fixture_group_size<'a>(b: Ptr) -> Def<'a>;
    fn pectin_fixture_group_count<'a>(b: Ptr) -> Def<'a>;
    fn pectin_fixture_subgroup_id<'a>(b: Ptr) -> Def<'a>;
    fn pectin_fixture_subgroup_count<'a>(b: Ptr) -> Def<'a>;
    fn pectin_fixture_half<'a>(b: Ptr, x: Def<'a>) -> Def<'a>;
    fn pectin_fixture_store_vector(b: Ptr, value: Def<'_>, address: Def<'_>, alignment: u32);
    fn pectin_fixture_array(b: Ptr, count: u32) -> Ptr;
    fn pectin_fixture_array_store(b: Ptr, var: Ptr, index: Def<'_>, value: Def<'_>);
    fn pectin_fixture_array_load<'a>(b: Ptr, var: Ptr, index: Def<'a>) -> Def<'a>;
    fn pectin_fixture_iteration(b: Ptr) -> Ptr;
    fn pectin_fixture_load_var<'a>(b: Ptr, var: Ptr) -> Def<'a>;
    fn pectin_fixture_store_var(b: Ptr, var: Ptr, value: Def<'_>);
    #[cfg(native_coarsen_test)]
    fn pectin_fixture_uge<'a>(b: Ptr, x: Def<'a>, y: Def<'a>) -> Pred<'a>;
    fn pectin_fixture_uge_imm<'a>(b: Ptr, x: Def<'a>, y: u64) -> Pred<'a>;
    fn pectin_fixture_memory_barrier(b: Ptr);
}

impl Fixture {
    pub(crate) fn compute(name: &core::ffi::CStr, shared: u32, physical: u32) -> Self {
        let fixture = Self::new(name, false);
        // SAFETY: Set metadata before emitting the first instruction.
        unsafe { pectin_fixture_setup(fixture.nir, shared, physical) };
        fixture
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Scenario {
    Ids,
    PackedHalf,
    ManyValues,
    Prefix,
    Escape,
    NestedPrefix,
    TwoSided,
    Phi,
    Loop,
    LoopPhi,
    OrdinaryLoop,
    Imageblock,
    ScopeNoneOnly,
    ManyPhis,
    NestedBarrier,
    IndirectLocal,
}
use Scenario::*;

fn save<'a>(b: Alu<'a>, value: Def<'a>) {
    // SAFETY: Store every component of this definition at shared offset zero.
    unsafe { pectin_fixture_store_vector(b.nir, value, b.imm_int(0), 16) };
}

impl Scenario {
    pub(crate) const ALL: [Self; 16] = [
        Ids,
        PackedHalf,
        ManyValues,
        Prefix,
        Escape,
        NestedPrefix,
        TwoSided,
        Phi,
        Loop,
        LoopPhi,
        OrdinaryLoop,
        Imageblock,
        ScopeNoneOnly,
        ManyPhis,
        NestedBarrier,
        IndirectLocal,
    ];

    pub(crate) fn shader(self, variant: u32) -> Fixture {
        let fixture = Fixture::compute(c"coarsen", 4096, 256);
        let b = fixture.alu();
        // SAFETY: The group vector, one-word UBO load and local invocation
        // index are compute inputs emitted into this fresh shader.
        let (condition, mut uniform, tid) = unsafe {
            let wg = pectin_fixture_group_id(b.nir);
            let condition = b.ieq_imm(b.channel(wg, 0), 0);
            let uniform = pectin_fixture_load_ubo(b.nir, 1, b.imm_int(0), b.imm_int(0), 4);
            let tid = pectin_fixture_local_index(b.nir);
            (condition, uniform, tid)
        };
        let value = b.iadd(tid, uniform);
        // SAFETY: Each handle is a live definition. The read-only walks
        // finish before the builder appends the next instruction.
        unsafe {
            check_uniform(condition.0);
            check_uniform(value.0);
            for _ in 0..19 {
                check_uniform(uniform.0);
                uniform = b.iadd_imm(uniform, 1);
            }
        }
        match self {
            Ids => ids(b, uniform, variant),
            PackedHalf => {
                // SAFETY: Narrow two scalar values and carry the packed
                // two- or four-lane vector across a workgroup barrier.
                unsafe {
                    let x = pectin_fixture_half(b.nir, value);
                    let y = pectin_fixture_half(b.nir, tid);
                    let v = if variant & 1 != 0 {
                        b.vec4(x, y, y, x)
                    } else {
                        b.vec2(x, y)
                    };
                    pectin_fixture_barrier(b.nir);
                    save(b, v);
                }
            }
            ManyValues => {
                let values: [_; 36] = core::array::from_fn(|i| b.iadd_imm(value, i as u64 + 1));
                // SAFETY: The active compute cursor separates all producers from their uses.
                unsafe { pectin_fixture_barrier(b.nir) };
                for v in values {
                    save(b, v);
                }
            }
            Prefix | Escape | NestedPrefix | TwoSided | Phi => {
                self.branch(b, condition, value, tid)
            }
            ManyPhis => many_phis(b, condition, value, tid),
            NestedBarrier => {
                // SAFETY: The two conditionals belong to the same builder.
                // Pop the innermost active branch first, as in the source.
                unsafe {
                    nir_push_if(b.nir, b.ieq_imm(uniform, 1));
                    save(b, tid);
                    nir_push_if(b.nir, condition);
                    save(b, value);
                    pectin_fixture_barrier(b.nir);
                    save(b, b.iadd_imm(value, 1));
                    pectin_fixture_pop_if(b.nir, ptr::null_mut());
                    pectin_fixture_pop_if(b.nir, ptr::null_mut());
                }
            }
            IndirectLocal => {
                // SAFETY: Both dynamic indices stay in the private 16-word
                // array. This local must survive SSA lowering and reject the pass.
                unsafe {
                    let array = pectin_fixture_array(b.nir, 16);
                    pectin_fixture_array_store(b.nir, array, b.iand_imm(tid, 15), value);
                    pectin_fixture_barrier(b.nir);
                    save(
                        b,
                        pectin_fixture_array_load(b.nir, array, b.iand_imm(value, 15)),
                    );
                }
            }
            Loop | LoopPhi | OrdinaryLoop => self.iterate(b, value),
            Imageblock => {
                let dst = b.vec4(value, tid, value, tid);
                // SAFETY: The final named format in the checked adapter
                // is the unsupported R8G8B8A8_UNORM subpass format.
                unsafe {
                    let format = pectin_fixture_slices(&mut [0; 16])[16];
                    pectin_fixture_imageblock_store(
                        b.nir,
                        b.imm_int(0),
                        dst,
                        value,
                        b.imm_ivec4(0, 0, 0, 0),
                        tid,
                        format,
                        true,
                    );
                }
            }
            ScopeNoneOnly => {
                // SAFETY: Emit a shared-memory fence with no execution scope.
                unsafe { pectin_fixture_memory_barrier(b.nir) };
            }
        }
        save(b, value);
        fixture
    }

    fn branch<'a>(self, b: Alu<'a>, condition: Pred<'a>, value: Def<'a>, tid: Def<'a>) {
        // SAFETY: All operands are defined before their use. Each pushed
        // branch is closed on the same builder. Only Phi merges two values.
        unsafe {
            let branch = nir_push_if(b.nir, condition);
            let x = b.iadd_imm(value, 3);
            if self == NestedPrefix {
                nir_push_if(b.nir, pectin_fixture_ne_zero(b.nir, tid));
                save(b, x);
                pectin_fixture_pop_if(b.nir, ptr::null_mut());
            } else {
                save(b, x);
            }
            pectin_fixture_barrier(b.nir);
            let left = b.imul_imm(if self == Escape { x } else { value }, 2);
            save(b, left);
            if matches!(self, Phi | TwoSided) {
                pectin_fixture_push_else(b.nir, branch);
                let right = b.iadd_imm(tid, 2);
                save(b, right);
                pectin_fixture_pop_if(b.nir, branch);
                if self == Phi {
                    save(b, pectin_fixture_phi(b.nir, left, right));
                }
            } else {
                pectin_fixture_pop_if(b.nir, branch);
            }
        }
    }

    fn iterate<'a>(self, b: Alu<'a>, value: Def<'a>) {
        // SAFETY: The scalar iteration variable belongs to this entry point.
        // The branch breaks from the active loop, with no live cursor after pop.
        unsafe {
            let iter = pectin_fixture_iteration(b.nir);
            pectin_fixture_store_var(b.nir, iter, b.imm_int(0));
            let node = nir_push_loop(b.nir);
            let step = pectin_fixture_load_var(b.nir, iter);
            nir_push_if(b.nir, pectin_fixture_uge_imm(b.nir, step, 3));
            pectin_fixture_break(b.nir);
            pectin_fixture_pop_if(b.nir, ptr::null_mut());
            let sum = b.iadd(value, step);
            if self != OrdinaryLoop {
                pectin_fixture_barrier(b.nir);
            }
            save(b, sum);
            pectin_fixture_store_var(b.nir, iter, b.iadd_imm(step, 1));
            nir_pop_loop(b.nir, node);
            if self == LoopPhi {
                save(b, pectin_fixture_load_var(b.nir, iter));
            }
        }
    }
}

fn ids<'a>(b: Alu<'a>, uniform: Def<'a>, variant: u32) {
    // SAFETY: Each system value has the original compute-stage vector
    // width. Store the complete values on opposite sides of the barrier.
    unsafe {
        let local = pectin_fixture_local_id(b.nir);
        let global = pectin_fixture_global_id(b.nir, if variant & 1 != 0 { 64 } else { 32 });
        let shape = pectin_fixture_group_size(b.nir);
        let id = pectin_fixture_subgroup_id(b.nir);
        let count = pectin_fixture_subgroup_count(b.nir);
        save(b, pectin_fixture_group_count(b.nir));
        pectin_fixture_barrier(b.nir);
        save(b, local);
        save(b, global);
        save(b, shape);
        save(b, b.iadd(id, count));
        save(b, uniform);
    }
}

fn many_phis<'a>(b: Alu<'a>, condition: Pred<'a>, value: Def<'a>, tid: Def<'a>) {
    // SAFETY: All 18 merge instructions follow both predecessor lists.
    // The second barrier is emitted only after the last phi.
    unsafe {
        let branch = nir_push_if(b.nir, condition);
        pectin_fixture_barrier(b.nir);
        let left: [_; 18] = core::array::from_fn(|i| b.iadd_imm(value, i as u64 + 1));
        pectin_fixture_push_else(b.nir, branch);
        let right: [_; 18] = core::array::from_fn(|i| b.iadd_imm(tid, i as u64 + 2));
        pectin_fixture_pop_if(b.nir, branch);
        let merged: [_; 18] =
            core::array::from_fn(|i| pectin_fixture_phi(b.nir, left[i], right[i]));
        pectin_fixture_barrier(b.nir);
        for v in merged {
            save(b, v);
        }
    }
}

#[cfg(native_coarsen_test)]
pub(crate) fn control(flags: u32) -> Fixture {
    let fixture = Fixture::compute(c"loop exit", 16, 256);
    let b = fixture.alu();
    // SAFETY: Emit one loop inside the uniform group guard. The flags
    // select the loop bound and place barriers before or after its break.
    unsafe {
        let group = b.channel(pectin_fixture_group_id(b.nir), 0);
        let tid = pectin_fixture_local_index(b.nir);
        nir_push_if(b.nir, b.ieq_imm(group, 0));
        let iter = pectin_fixture_iteration(b.nir);
        pectin_fixture_store_var(b.nir, iter, b.imm_int(0));
        let node = nir_push_loop(b.nir);
        let step = pectin_fixture_load_var(b.nir, iter);
        let limit = if flags & 1 != 0 { tid } else { b.imm_int(3) };
        nir_push_if(b.nir, pectin_fixture_uge(b.nir, step, limit));
        if flags & 2 != 0 {
            pectin_fixture_barrier(b.nir);
        }
        pectin_fixture_break(b.nir);
        pectin_fixture_pop_if(b.nir, ptr::null_mut());
        if flags & 4 != 0 {
            pectin_fixture_barrier(b.nir);
        }
        save(b, tid);
        pectin_fixture_store_var(b.nir, iter, b.iadd_imm(step, 1));
        nir_pop_loop(b.nir, node);
        pectin_fixture_pop_if(b.nir, ptr::null_mut());
    }
    fixture
}
