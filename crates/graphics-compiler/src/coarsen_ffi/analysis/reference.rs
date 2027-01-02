//! Resource and divergence checks from coarsen_reference.inc and
//! uneven_reference.inc at 05e619e8. Inspect raw texture tags, binding
//! sources and intrinsic names independently of Access and Usage::track.
use super::{CleanupPass, Context, Ctx, Graph, Operand, Ops, Read, Source, Usage};
use crate::coarsen_ffi::reference::flow::Barriers;
use crate::sampling_nir::fixture::Fixture;
use core::ffi::CStr;
use core::marker::PhantomData;
use core::mem::MaybeUninit;
use core::ptr::{self, NonNull};

// SAFETY: compiler_abi.c allocates the scan job and its pipeline together.
// Divergence transfers a separate Mesa clone for metadata cleanup.
unsafe extern "C" {
    fn pectin_fixture_analysis() -> &'static Ops;
    fn pectin_fixture_scan(shader: Context, usage: &mut *mut Usage) -> Context;
    fn pectin_fixture_divergence(job: Context) -> Source;
    fn pectin_fixture_cleanup(shader: Context, pass: CleanupPass) -> bool;
}

pub(in crate::coarsen_ffi) struct Scan<'a> {
    ops: &'static Ops,
    job: Context,
    usage: *mut Usage,
    owner: PhantomData<&'a Fixture>,
}

impl<'a> Scan<'a> {
    pub(in crate::coarsen_ffi) fn new(owner: &'a Fixture) -> Self {
        let mut usage = ptr::null_mut();
        // SAFETY: The shared template lives at least as long as the job.
        // All writes target the scan job's private pipeline or a fresh clone.
        unsafe {
            let job = pectin_fixture_scan(owner.shader(None), &mut usage);
            Self {
                ops: pectin_fixture_analysis(),
                job,
                usage,
                owner: PhantomData,
            }
        }
    }

    pub(in crate::coarsen_ffi) fn scan(&mut self) -> Usage {
        // SAFETY: This scan exclusively fills the in-job Usage record.
        // Copy only its value fields before releasing the allocation.
        unsafe {
            self.ops.scan(self.job);
            self.usage.read()
        }
    }

    pub(in crate::coarsen_ffi) fn uneven(&mut self) -> bool {
        // SAFETY: The job pins the new clone's private cursor through the
        // last cleanup. The production walk releases the clone on return.
        unsafe {
            self.ops
                .divergence(pectin_fixture_divergence(self.job), pectin_fixture_cleanup)
        }
    }

    unsafe fn next(&mut self, cursor: Context, divergence: bool) -> Option<Graph<'_>> {
        // SAFETY: The cursor belongs to this job and selects one live
        // implementation. Do not advance again until the graph borrow ends.
        let function = NonNull::new(unsafe { (self.ops.function)(cursor, divergence) })?;
        // SAFETY: The native table is the immutable wg_operations record.
        let read = Read(unsafe { &*self.ops.workgroup.cast() });
        Some(Graph {
            read,
            ctx: Ctx(function, PhantomData),
        })
    }

    pub(in crate::coarsen_ffi) fn reference_scan(&mut self) -> Usage {
        let mut usage = Usage::default();
        // SAFETY: This job retains an unmodified template and separate
        // cursor. Native iteration initializes an operand at each success.
        unsafe {
            let source = (self.ops.template_source)(self.job);
            let mut shape = source.shared > 0 || source.buffers != 0;
            let mut barriers = Barriers::default();
            while let Some(graph) = self.next(source.cursor, false) {
                usage.has_barrier |= graph.barriers(None, false, false, &mut barriers);
                let mut input = MaybeUninit::uninit();
                while (self.ops.access)(source.cursor, &mut input) {
                    self.track(&mut usage, &mut shape, input.assume_init_read());
                }
            }
            usage.buf_used_mask |= usage.buf_write_mask;
            usage.retile_ok = !shape;
            usage.coarsen_ok = !barriers.bad_jump;
            usage.bar_in_loop = barriers.in_loop;
            usage.bar_if_phi = barriers.bad_jump;
        }
        usage
    }

    unsafe fn track(&self, usage: &mut Usage, shape: &mut bool, operand: Operand) {
        if operand.intrinsic.is_null() {
            let bit = 1 << (operand.index & 31);
            if matches!(operand.texture_op, 8 | 11) {
                usage.tex_query_mask |= bit;
            } else {
                usage.tex_read_mask |= bit;
                if !matches!(operand.texture_op, 4 | 5) {
                    // SAFETY: A non-fetch, non-query texture operation
                    // retains its initialized sampler field during this walk.
                    usage.smp_mask |= 1 << (unsafe { *operand.sampler } & 31);
                }
            }
            return;
        }
        if operand.name.is_null() {
            return;
        }
        // SAFETY: Mesa stores NUL-terminated intrinsic names in a static table.
        let name = unsafe { CStr::from_ptr(operand.name) }.to_bytes();
        let binding = |source| {
            let mut index = 0;
            // SAFETY: The current intrinsic remains linked. The native
            // projection checks the source count and requires a constant.
            unsafe { (self.ops.index)(operand.intrinsic, source, &mut index) }
                .then_some(1 << (index & 31))
        };
        match name {
            b"load_ubo" | b"load_ssbo" | b"get_ssbo_size" => {
                usage.buf_used_mask |= binding(0).unwrap_or(u32::MAX);
            }
            b"store_ssbo" | b"ssbo_atomic" | b"ssbo_atomic_swap" => {
                let source = u32::from(name == b"store_ssbo");
                usage.buf_write_mask |= binding(source).unwrap_or(u32::MAX);
            }
            b"image_store" => usage.tex_write_mask |= binding(0).unwrap_or(0),
            b"load_local_invocation_id"
            | b"load_local_invocation_index"
            | b"load_workgroup_id"
            | b"load_num_workgroups"
            | b"load_workgroup_size"
            | b"barrier"
            | b"load_shared"
            | b"store_shared" => *shape = true,
            b"load_subgroup_id"
            | b"load_num_subgroups"
            | b"load_subgroup_invocation"
            | b"load_subgroup_size" => {
                *shape = true;
                usage.has_subgroup = true;
            }
            _ => {
                let name = core::str::from_utf8(name).expect("Mesa intrinsic name");
                if name.contains("shared") {
                    *shape = true;
                }
                if ["subgroup", "quad", "shuffle", "ballot", "vote"]
                    .iter()
                    .any(|needle| name.contains(needle))
                {
                    *shape = true;
                    usage.has_subgroup = true;
                }
            }
        }
    }

    pub(in crate::coarsen_ffi) fn reference_uneven(&mut self) -> bool {
        use CleanupPass::*;
        // SAFETY: This clone is private through the last native cleanup.
        // Read only divergent_break metadata on the resulting control tree,
        // then discard the whole clone after all graph handles have expired.
        unsafe {
            let source = pectin_fixture_divergence(self.job);
            let apply = |pass| pectin_fixture_cleanup(source.shader, pass);
            apply(LowerVarsToSsa);
            loop {
                let mut progress = false;
                for pass in [
                    CopyPropagation,
                    RemovePhis,
                    ConstantFolding,
                    DeadControlFlow,
                    DeadCode,
                ] {
                    progress |= apply(pass);
                }
                if !progress {
                    break;
                }
            }
            apply(ConvertToLcssa);
            apply(DivergenceAnalysis);
            let mut uneven = false;
            while let Some(graph) = self.next(source.cursor, true) {
                uneven = uneven || graph.uneven(None, false);
            }
            (self.ops.release)(source.shader);
            uneven
        }
    }
}

impl Drop for Scan<'_> {
    fn drop(&mut self) {
        // SAFETY: The job has no retained clone. Its first field is also
        // the allocation base, and the borrowed template stays with Fixture.
        unsafe { crate::compiler_ffi::free(self.job) }
    }
}
