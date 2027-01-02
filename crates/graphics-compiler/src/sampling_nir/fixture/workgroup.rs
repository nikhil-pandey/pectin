//! The workgroup inputs shared by the coarsening and variant comparisons.
//! Keep instruction order, including unused uniform expressions, because
//! both workloads compare complete serialized Mesa graphs.
use super::{Alu, Def, Fixture, MESA_SLICE_FORMATS, Ptr, nir_if_phi, nir_push_else};
use crate::coarsen_ffi::check_uniform;
use crate::sampling_nir::Pred;
use crate::sampling_nir::imageblock::{
    Jump, nir_pop_if, nir_pop_loop, nir_push_if, nir_push_loop, pectin_ib_jump,
};
use core::ptr;

// SAFETY: These inline Mesa operations borrow a variable and operands
// belonging to the same shader as this compute builder.
unsafe extern "C" {
    safe static pectin_sample_inline_store_array_var:
        for<'a> unsafe extern "C" fn(Alu<'a>, Ptr, Def<'a>, Def<'a>, u32);
    safe static pectin_sample_inline_load_array_var:
        for<'a> unsafe extern "C" fn(Alu<'a>, Ptr, Def<'a>) -> Def<'a>;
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
    let mask = (1 << value.shape().0) - 1;
    b.store_shared(value, b.imm_int(0), 0, 16, 0, mask);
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
        let wg = b.load_workgroup_id();
        let condition = b.ieq_imm(b.channel(wg, 0), 0);
        let mut uniform = b.fixture_ubo(1, b.imm_int(0), b.imm_int(0), 4);
        let tid = b.local_index();
        let value = b.iadd(tid, uniform);
        // SAFETY: Each handle is a live definition. The read-only walks
        // finish before the builder appends the next instruction.
        unsafe {
            check_uniform(Def(condition.0, core::marker::PhantomData));
            check_uniform(value);
            for _ in 0..19 {
                check_uniform(uniform);
                uniform = b.iadd_imm(uniform, 1);
            }
        }
        match self {
            Ids => ids(b, uniform, variant),
            PackedHalf => {
                let x = b.u2u16(value);
                let y = b.u2u16(tid);
                let v = if variant & 1 != 0 {
                    b.vec4(x, y, y, x)
                } else {
                    b.vec2(x, y)
                };
                b.shared_barrier(true);
                save(b, v);
            }
            ManyValues => {
                let values: [_; 36] = core::array::from_fn(|i| b.iadd_imm(value, i as u64 + 1));
                b.shared_barrier(true);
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
                    b.shared_barrier(true);
                    save(b, b.iadd_imm(value, 1));
                    nir_pop_if(b.nir, ptr::null_mut());
                    nir_pop_if(b.nir, ptr::null_mut());
                }
            }
            IndirectLocal => {
                // SAFETY: Both dynamic indices stay in the private 16-word
                // array. This local must survive SSA lowering and reject the pass.
                unsafe {
                    let array = b.local_array(16);
                    pectin_sample_inline_store_array_var(b, array, b.iand_imm(tid, 15), value, 1);
                    b.shared_barrier(true);
                    save(
                        b,
                        pectin_sample_inline_load_array_var(b, array, b.iand_imm(value, 15)),
                    );
                }
            }
            Loop | LoopPhi | OrdinaryLoop => self.iterate(b, value),
            Imageblock => {
                let dst = b.vec4(value, tid, value, tid);
                // The final named format is the unsupported R8G8B8A8_UNORM subpass.
                b.imageblock_store(
                    [b.imm_int(0), dst, value, b.imm_ivec4(0, 0, 0, 0), tid],
                    MESA_SLICE_FORMATS[16],
                    true,
                );
            }
            ScopeNoneOnly => b.shared_barrier(false),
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
                nir_push_if(b.nir, b.ine_imm(tid, 0));
                save(b, x);
                nir_pop_if(b.nir, ptr::null_mut());
            } else {
                save(b, x);
            }
            b.shared_barrier(true);
            let left = b.imul_imm(if self == Escape { x } else { value }, 2);
            save(b, left);
            if matches!(self, Phi | TwoSided) {
                nir_push_else(b.nir, branch);
                let right = b.iadd_imm(tid, 2);
                save(b, right);
                nir_pop_if(b.nir, branch);
                if self == Phi {
                    save(b, nir_if_phi(b.nir, left, right));
                }
            } else {
                nir_pop_if(b.nir, branch);
            }
        }
    }

    fn iterate<'a>(self, b: Alu<'a>, value: Def<'a>) {
        // SAFETY: The scalar iteration variable belongs to this entry point.
        // The branch breaks from the active loop, with no live cursor after pop.
        unsafe {
            let iter = b.counter(c"iteration");
            iter.store(b.imm_int(0));
            let node = nir_push_loop(b.nir);
            let step = iter.load();
            nir_push_if(b.nir, b.uge_imm(step, 3));
            pectin_ib_jump(b.nir, Jump::Break);
            nir_pop_if(b.nir, ptr::null_mut());
            let sum = b.iadd(value, step);
            if self != OrdinaryLoop {
                b.shared_barrier(true);
            }
            save(b, sum);
            iter.store(b.iadd_imm(step, 1));
            nir_pop_loop(b.nir, node);
            if self == LoopPhi {
                save(b, iter.load());
            }
        }
    }
}

fn ids<'a>(b: Alu<'a>, uniform: Def<'a>, variant: u32) {
    let local = b.load_local_invocation_id();
    let global = b.load_global_invocation_id(if variant & 1 != 0 { 64 } else { 32 });
    let shape = b.load_workgroup_size();
    let id = b.load_subgroup_id();
    let count = b.load_num_subgroups();
    save(b, b.load_num_workgroups());
    b.shared_barrier(true);
    save(b, local);
    save(b, global);
    save(b, shape);
    save(b, b.iadd(id, count));
    save(b, uniform);
}

fn many_phis<'a>(b: Alu<'a>, condition: Pred<'a>, value: Def<'a>, tid: Def<'a>) {
    // SAFETY: All 18 merge instructions follow both predecessor lists.
    // The second barrier is emitted only after the last phi.
    unsafe {
        let branch = nir_push_if(b.nir, condition);
        b.shared_barrier(true);
        let left: [_; 18] = core::array::from_fn(|i| b.iadd_imm(value, i as u64 + 1));
        nir_push_else(b.nir, branch);
        let right: [_; 18] = core::array::from_fn(|i| b.iadd_imm(tid, i as u64 + 2));
        nir_pop_if(b.nir, branch);
        let merged: [_; 18] = core::array::from_fn(|i| nir_if_phi(b.nir, left[i], right[i]));
        b.shared_barrier(true);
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
        let group = b.channel(b.load_workgroup_id(), 0);
        let tid = b.local_index();
        nir_push_if(b.nir, b.ieq_imm(group, 0));
        let iter = b.counter(c"iteration");
        iter.store(b.imm_int(0));
        let node = nir_push_loop(b.nir);
        let step = iter.load();
        let limit = if flags & 1 != 0 { tid } else { b.imm_int(3) };
        nir_push_if(b.nir, b.unsigned_ge(step, limit));
        if flags & 2 != 0 {
            b.shared_barrier(true);
        }
        pectin_ib_jump(b.nir, Jump::Break);
        nir_pop_if(b.nir, ptr::null_mut());
        if flags & 4 != 0 {
            b.shared_barrier(true);
        }
        save(b, tid);
        iter.store(b.iadd_imm(step, 1));
        nir_pop_loop(b.nir, node);
        nir_pop_if(b.nir, ptr::null_mut());
    }
    fixture
}
