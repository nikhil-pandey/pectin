//! The immutable template supplies resource operands. Divergence analysis
//! instead owns a temporary copy, leaving the template intact for reuse.

use super::{Ctx, Graph, Read};
use crate::coarsen::{self, Control};
use crate::compiler::variant::{Cleanup, CleanupPass};
use crate::compiler::{Access, Usage};
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

type Context = *mut c_void;
type Apply = unsafe extern "C" fn(Context, CleanupPass) -> bool;

#[repr(C)]
struct Source {
    cursor: Context,
    shader: Context,
    usage: *mut Usage,
    shared: u32,
    buffers: u32,
}

#[repr(C)]
struct Operand {
    name: *const c_char,
    sampler: *const u32,
    index: u32,
    texture_op: u32,
    intrinsic: *const c_void,
}

#[repr(C)]
pub(crate) struct Ops {
    workgroup: *const c_void,
    template_source: unsafe extern "C" fn(Context) -> Source,
    divergence_source: unsafe extern "C" fn(Context) -> Source,
    function: unsafe extern "C" fn(Context, bool) -> Context,
    access: unsafe extern "C" fn(Context, &mut MaybeUninit<Operand>) -> bool,
    pub(crate) release: unsafe extern "C" fn(Context),
    index: unsafe extern "C" fn(*const c_void, u32, &mut u32) -> bool,
}

const _: () = {
    assert!(size_of::<Source>() == 32 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, cursor) == 0 && offset_of!(Source, shader) == 8);
    assert!(offset_of!(Source, usage) == 16 && offset_of!(Source, shared) == 24);
    assert!(offset_of!(Source, buffers) == 28);
    assert!(size_of::<Operand>() == 32 && align_of::<Operand>() == 8);
    assert!(offset_of!(Operand, name) == 0 && offset_of!(Operand, sampler) == 8);
    assert!(offset_of!(Operand, index) == 16 && offset_of!(Operand, texture_op) == 20);
    assert!(offset_of!(Operand, intrinsic) == 24);
    assert!(size_of::<Ops>() == 56 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, workgroup) == 0 && offset_of!(Ops, template_source) == 8);
    assert!(offset_of!(Ops, divergence_source) == 16 && offset_of!(Ops, function) == 24);
    assert!(offset_of!(Ops, access) == 32 && offset_of!(Ops, release) == 40);
    assert!(offset_of!(Ops, index) == 48);
};

impl Ops {
    /// # Safety
    /// Supply the live exclusive scan cursor for a read-only shader and
    /// the immutable wg_ops table. Each function supplies a fresh graph
    /// context until the next advance. Divergence requires a prepared clone.
    unsafe fn next(&self, cursor: Context, divergence: bool) -> Option<Control> {
        // SAFETY: Synchronous iteration selects a function with an
        // implementation, or returns null when the walk is complete.
        let function = NonNull::new(unsafe { (self.function)(cursor, divergence) })?;
        // SAFETY: The native table is wg_operations from mfcs_coarsen.h.
        // Its graph handles are borrowed only for this function walk.
        let ops = unsafe { &*self.workgroup.cast::<super::Ops<'_>>() };
        let graph = Graph {
            read: Read(ops),
            ctx: Ctx(function, PhantomData),
        };
        Some(coarsen::control(&graph, None, false).0)
    }

    /// # Safety
    /// Supply a live creation job and the callbacks from mfcs.c. The
    /// template remains immutable and its usage slot exclusive throughout
    /// the scan. The cursor must meet the requirements of Self::next.
    pub(crate) unsafe fn scan(&self, job: Context) -> bool {
        // SAFETY: The creation job owns the template and cursor.
        let source = unsafe { (self.template_source)(job) };
        let mut usage = Usage::new(source.shared, source.buffers);
        // SAFETY: Walking this template requires no divergence metadata.
        while let Some(flow) = unsafe { self.next(source.cursor, false) } {
            usage.barriers(flow.barrier, flow.in_loop, flow.bad_jump);
            let mut operand = MaybeUninit::uninit();
            // SAFETY: The native cursor reads one function in instruction
            // order and initializes a complete operand on success.
            while unsafe { (self.access)(source.cursor, &mut operand) } {
                // SAFETY: The cursor filled all fields of the projected operand.
                let op = unsafe { operand.assume_init_read() };
                let name = if op.name.is_null() {
                    &[][..]
                } else {
                    // SAFETY: Mesa exposes static NUL-terminated names.
                    unsafe { CStr::from_ptr(op.name) }.to_bytes()
                };
                let (access, index) = if op.intrinsic.is_null() {
                    (Access::texture(op.texture_op), Some(op.index))
                } else {
                    let (access, source) = Access::intrinsic(name);
                    let index = source.and_then(|source| {
                        let mut value = 0;
                        // SAFETY: The read-only cursor keeps this intrinsic
                        // live. The adapter checks its source count before
                        // projecting a constant into the exclusive output.
                        unsafe { (self.index)(op.intrinsic, source, &mut value) }.then_some(value)
                    });
                    (access, index)
                };
                let sampler = if matches!(access, Access::Sample) {
                    // SAFETY: Only a sampling instruction requires this initialized
                    // field. The immutable shader stays live through the scan.
                    unsafe { *op.sampler }
                } else {
                    0
                };
                usage.track(access, index, sampler, name);
            }
        }
        let in_loop = usage.bar_in_loop;
        // SAFETY: The unpublished pipeline has a separate usage slot.
        unsafe { source.usage.write(usage) };
        in_loop
    }

    /// # Safety
    /// The locked variant job lends its fully lowered shader for validation
    /// and transfers a separate template clone to Self::divergence. The
    /// cleanup callback must synchronously apply each pass on that clone.
    pub(crate) unsafe fn uneven(&self, job: Context, cleanup: Apply) -> bool {
        // SAFETY: Native validation precedes cloning the original template.
        let source = unsafe { (self.divergence_source)(job) };
        // SAFETY: The new clone has no outstanding instruction handles.
        unsafe { self.divergence(source, cleanup) }
    }

    /// # Safety
    /// Supply a fresh private shader clone, its unstarted cursor meeting
    /// Self::next's requirements and the synchronous cleanup callback.
    unsafe fn divergence(&self, source: Source, cleanup: Apply) -> bool {
        Cleanup::Divergence.run(|pass| {
            // SAFETY: No graph handles are borrowed until cleanup finishes.
            unsafe { cleanup(source.shader, pass) }
        });
        let mut uneven = false;
        // SAFETY: LCSSA and divergence metadata are now available.
        while let Some(flow) = unsafe { self.next(source.cursor, true) } {
            if flow.uneven {
                uneven = true;
                break;
            }
        }
        // SAFETY: All function-local handles have expired. This is the
        // only owner of the clone, including when the scan stopped early.
        unsafe { (self.release)(source.shader) };
        uneven
    }
}

#[cfg(native_coarsen_test)]
/// # Safety
/// Keep a complete private template live for both scans.
pub(super) unsafe fn observe(shader: Context) -> (Usage, bool) {
    // SAFETY: compiler_abi.c allocates one job with inline pipeline and scan
    // storage. The second scan transfers ownership of a fresh shader clone.
    unsafe extern "C" {
        fn pectin_fixture_analysis() -> &'static Ops;
        fn pectin_fixture_scan(shader: Context, usage: &mut *mut Usage) -> Context;
        fn pectin_fixture_divergence(job: Context) -> Source;
        fn pectin_fixture_cleanup(shader: Context, pass: CleanupPass) -> bool;
    }
    let mut usage = core::ptr::null_mut();
    // SAFETY: Only this synchronous job uses the template and its field.
    // The divergence pass releases its separate clone before we free the
    // short-lived scan storage. Usage has no references into that storage.
    unsafe {
        let ops = pectin_fixture_analysis();
        let job = pectin_fixture_scan(shader, &mut usage);
        ops.scan(job);
        let result = usage.read();
        let uneven = ops.divergence(pectin_fixture_divergence(job), pectin_fixture_cleanup);
        crate::compiler_ffi::free(job);
        (result, uneven)
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// Transfer the private clone and cursor as described by Ops::divergence.
// SAFETY: Sole comparison adapter for the divergence scan in mfcs.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_cs_uneven(ops: &Ops, source: Source, cleanup: Apply) -> bool {
    // SAFETY: The fixture clones its template specifically for this pass.
    unsafe { ops.divergence(source, cleanup) }
}
