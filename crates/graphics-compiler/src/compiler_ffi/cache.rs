//! One locked cache request, including any lowering of the newly inserted
//! variant. Mesa owns the clone and its current shared-memory requirement.

#[cfg(native_variant_test)]
pub(super) mod reference;

use super::{VariantKey, free, snprintf};
use crate::coarsen_ffi::instructions::Edit;
use crate::compiler::pipeline::{self, Cache};
use crate::compiler::variant::{Cleanup, CleanupPass, Stage, Step, Variant};
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_v3d::compiler::{ComputeStage, now_ns, record_setup};

// SAFETY: Sole process-wide cache writer switch from mfcs.h.
#[unsafe(no_mangle)]
extern "C" fn mfcs_write_cache_behind() {
    pectin_graphics_v3d::compiler::write_cache_behind();
}

type Entry = *mut c_void;
type Inspect = unsafe extern "C" fn(Entry) -> Node;

#[repr(C)]
struct Node {
    next: Entry,
    key: *const VariantKey,
    program: *mut c_void,
    compiled: bool,
}

/// # Safety
/// Hold the device lock over the exclusive, acyclic list of retired variants.
/// Inspect lends the successor and embedded program until this node is freed.
/// No jobs reference a compiled program. Unlock releases that lock on this
/// thread. Release the private Mesa template once before returning the
/// pipeline's calloc allocation. Callbacks cannot unwind or reenter.
// SAFETY: Sole implementation of pectin_cs_destroy in mfcs_dispatch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_destroy(
    pipeline: *mut c_void,
    mut head: Entry,
    template: *mut c_void,
    device: *mut c_void,
    inspect: Inspect,
    unlock: unsafe extern "C" fn(),
    release_shader: unsafe extern "C" fn(*mut c_void),
) {
    pipeline::release(
        || {
            if head.is_null() {
                return None;
            }
            let entry = head;
            // SAFETY: The lock pins this node through inspection and cleanup.
            let node = unsafe { inspect(entry) };
            head = node.next;
            Some((entry, node.program, node.compiled))
        },
        |program| {
            // SAFETY: Only successfully compiled records own a live program.
            unsafe { pectin_graphics_v3d::compiler::release_compute_pipeline(device, program) };
        },
        // SAFETY: The successor was saved and the program has been retired.
        |entry| unsafe { free(entry) },
    );
    // SAFETY: The list is gone. Only this caller owns the template and
    // pipeline, so both can be released outside the lock in that order.
    unsafe {
        unlock();
        release_shader(template);
        free(pipeline);
    }
}

#[repr(C)]
pub(super) struct Request {
    context: *mut c_void,
    current: *mut Entry,
    output: *mut Entry,
    head: *mut Entry,
    count: *mut u32,
    name: *const c_char,
    error: *mut c_char,
    capacity: usize,
    failed: *const bool,
    exact: u32,
    writes: u32,
}

#[derive(Default)]
#[repr(C)]
struct Allocation {
    entry: Entry,
    next: *mut Entry,
    ok: *mut bool,
    shared: *const u32,
    units: *const u32,
    instructions: *const u32,
}

#[repr(C)]
struct Program {
    variant: Variant,
    shader: *mut c_void,
    shared: *const u32,
}

#[repr(C)]
pub(super) struct Ops {
    inspect: Inspect,
    allocate: unsafe extern "C" fn(*mut c_void) -> Allocation,
    describe: unsafe extern "C" fn(*mut c_void) -> Program,
    apply: unsafe extern "C" fn(*mut c_void, Step, u32),
    cleanup: unsafe extern "C" fn(*mut c_void, CleanupPass) -> bool,
    analysis: &'static crate::coarsen_ffi::analysis::Ops,
    passes: &'static crate::coarsen_ffi::passes::Ops,
    target: unsafe extern "C" fn(*mut c_void, bool) -> ComputeStage,
    open: crate::nir_ffi::Open,
    lower: unsafe extern "C" fn(*mut c_void, u32) -> bool,
    log: unsafe extern "C" fn(*const c_char, ...),
}

const _: () = {
    assert!(size_of::<Node>() == 32 && align_of::<Node>() == 8);
    assert!(offset_of!(Node, next) == 0 && offset_of!(Node, key) == 8);
    assert!(offset_of!(Node, program) == 16 && offset_of!(Node, compiled) == 24);
    assert!(size_of::<Request>() == 80 && align_of::<Request>() == 8);
    assert!(offset_of!(Request, context) == 0 && offset_of!(Request, current) == 8);
    assert!(offset_of!(Request, output) == 16 && offset_of!(Request, head) == 24);
    assert!(offset_of!(Request, count) == 32 && offset_of!(Request, name) == 40);
    assert!(offset_of!(Request, error) == 48 && offset_of!(Request, capacity) == 56);
    assert!(offset_of!(Request, failed) == 64 && offset_of!(Request, exact) == 72);
    assert!(offset_of!(Request, writes) == 76);
    assert!(size_of::<Allocation>() == 48 && align_of::<Allocation>() == 8);
    assert!(offset_of!(Allocation, entry) == 0 && offset_of!(Allocation, next) == 8);
    assert!(offset_of!(Allocation, ok) == 16 && offset_of!(Allocation, shared) == 24);
    assert!(offset_of!(Allocation, units) == 32 && offset_of!(Allocation, instructions) == 40);
    assert!(size_of::<Program>() == 56 && align_of::<Program>() == 8);
    assert!(offset_of!(Program, variant) == 0 && offset_of!(Program, shader) == 40);
    assert!(offset_of!(Program, shared) == 48);
    assert!(size_of::<Ops>() == 88 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, inspect) == 0 && offset_of!(Ops, allocate) == 8);
    assert!(offset_of!(Ops, describe) == 16 && offset_of!(Ops, apply) == 24);
    assert!(offset_of!(Ops, cleanup) == 32 && offset_of!(Ops, analysis) == 40);
    assert!(offset_of!(Ops, passes) == 48 && offset_of!(Ops, target) == 56);
    assert!(offset_of!(Ops, open) == 64 && offset_of!(Ops, lower) == 72);
    assert!(offset_of!(Ops, log) == 80);
};

impl Request {
    /// # Safety
    /// The compiler lock pins this freshly inserted entry. The backend has
    /// consumed the shader and initialized the program fields on success.
    unsafe fn publish(
        &self,
        ops: &Ops,
        key: &VariantKey,
        node: &Allocation,
        uneven: bool,
        ok: bool,
    ) -> bool {
        let [x, y, z] = key.local;
        // SAFETY: Only this request can publish the result. A failed node
        // stays linked, so lookup can reject the same key without recompiling.
        unsafe { *node.ok = ok };
        if !ok {
            // SAFETY: Name is terminated. The caller lends a separate error
            // buffer and the logger consumes the message synchronously.
            unsafe {
                snprintf(
                    self.error,
                    self.capacity,
                    c"%s: V3D compile failed (local %ux%ux%u)".as_ptr(),
                    self.name,
                    x,
                    y,
                    z,
                );
                (ops.log)(c"mfcs: %s".as_ptr(), self.error);
            }
            return false;
        }
        let bounded = if key.bounded != 0 { c" bounded" } else { c"" };
        let coarsened = if key.coarsened != 0 {
            c" coarsened"
        } else {
            c""
        };
        let loops = if uneven { c", uneven loops" } else { c"" };
        // SAFETY: The locked program and count are live. All variadic counts
        // are C unsigned ints and all strings remain terminated through logging.
        unsafe {
            (ops.log)(
                c"mfcs: %s variant #%u: local %ux%ux%u%s%s (ib %ux%u, shared %u B, tmu %u) -> %u QPU instructions%s".as_ptr(),
                self.name, *self.count, x, y, z, bounded.as_ptr(), coarsened.as_ptr(),
                u32::from(key.width), u32::from(key.height), *node.shared, *node.units, *node.instructions, loops.as_ptr(),
            );
        }
        true
    }

    /// # Safety
    /// Hold the compiler lock throughout. Each cursor result denotes a live
    /// immutable key. Current tracks the cursor or new record and output is
    /// an exclusive, disjoint slot. Lend a terminated name and separate
    /// diagnostic storage. The head and count remain writable through insertion.
    /// Keep the node even on failure. Describe
    /// lends the clone and its shared-size field until Compile or Discard.
    /// All callbacks are synchronous, never unwind and retain no temporaries.
    pub(super) unsafe fn resolve(self, key: &VariantKey, ops: &Ops) -> bool {
        // SAFETY: The locked request transfers its shader to the backend.
        unsafe { self.resolve_with(key, ops, |target| target.compile()) }
    }

    /// # Safety
    /// The same lock, list and storage requirements as resolve apply here.
    /// The provided compiler consumes the private clone exactly once. A
    /// successful result must leave initialized program fields for publish.
    pub(super) unsafe fn resolve_with(
        self,
        key: &VariantKey,
        ops: &Ops,
        mut compile: impl FnMut(ComputeStage) -> bool,
    ) -> bool {
        let context = self.context;
        // SAFETY: The checked layout of VariantKey has no padding. The
        // comparison includes all explicit reserved bytes of sampler keys.
        let bytes = unsafe { &*ptr::from_ref(key).cast::<pipeline::Key>() };
        let mut start = 0;
        let mut node = Allocation::default();
        // SAFETY: The caller has locked the list for this entire request.
        let mut entry = unsafe { *self.head };
        let ok = pipeline::request(
            bytes,
            // SAFETY: The compiler lock pins this pipeline's current count.
            unsafe { *self.count },
            || {
                // SAFETY: The active context has an exclusive current slot.
                // On a miss, leave it empty until the new allocation succeeds.
                unsafe { *self.current = entry };
                if entry.is_null() {
                    return None;
                }
                // SAFETY: The locked node lends its successor and fully
                // initialized key through lookup, including on a failed hit.
                let candidate = unsafe { (ops.inspect)(entry) };
                entry = candidate.next;
                // SAFETY: The stored key uses the same checked byte layout
                // as the request, and is immutable until pipeline teardown.
                let key = unsafe { &*candidate.key.cast::<pipeline::Key>() };
                Some((key, candidate.compiled))
            },
            |step, serial| match step {
                Cache::PreviousFailure => {
                    // SAFETY: Lookup retains the pipeline name and error span.
                    unsafe {
                        snprintf(
                            self.error,
                            self.capacity,
                            c"%s: this binding/threadgroup combination failed to compile earlier"
                                .as_ptr(),
                            self.name,
                        );
                    }
                    true
                }
                Cache::Insert => {
                    start = now_ns();
                    // SAFETY: Native allocation copies the key and returns
                    // either an unlinked node or a zero record. Publish the
                    // cursor first and commit the new head only on success.
                    unsafe {
                        node = (ops.allocate)(context);
                        *self.current = node.entry;
                        if node.entry.is_null() {
                            return false;
                        }
                        *node.next = *self.head;
                        *self.head = node.entry;
                        *self.count = serial;
                    }
                    true
                }
                Cache::Lower => {
                    let forbidden = key.forbidden(self.exact, self.writes);
                    // SAFETY: The node owns a fresh clone through all edits.
                    // Texture lowering starts only after its context is ready.
                    unsafe {
                        (ops.lower)(context, forbidden)
                            && crate::nir_ffi::textures(
                                ops.open,
                                context,
                                crate::nir_ffi::Kind::Compute,
                            )
                    }
                }
                Cache::Discard => {
                    // SAFETY: Lower always installs a clone. Release it once
                    // before reading the independent lower-context diagnostic.
                    unsafe {
                        (ops.analysis.release)((ops.describe)(context).shader);
                        if *self.failed {
                            (ops.log)(c"mfcs: %s: %s".as_ptr(), self.name, self.error);
                        } else {
                            (ops.log)(c"mfcs: %s".as_ptr(), self.error);
                        }
                    }
                    true
                }
                Cache::HasShared => {
                    // SAFETY: All lowering passed. Read the final live shared
                    // size before deciding whether to pack the accesses.
                    unsafe { *(ops.describe)(context).shared != 0 }
                }
                Cache::Pack => {
                    // SAFETY: The shared clone is exclusively owned until Compile.
                    unsafe { Edit::Pack.run(ops.open, context) }
                }
                Cache::Compile => {
                    // SAFETY: All lowering and packing has completed. Validate
                    // the variant and analyze a private clone of its template.
                    let uneven = unsafe { ops.analysis.uneven(context, ops.cleanup) };
                    record_setup(0, now_ns().wrapping_sub(start));
                    // SAFETY: The backend consumes this clone even on failure.
                    // Only this request writes the newly inserted node.
                    unsafe {
                        let target = (ops.target)(context, uneven);
                        #[cfg(all(native_pipeline_test, feature = "comparison"))]
                        crate::pipeline_test::partial_groups::capture(&target);
                        let compiled = compile(target);
                        self.publish(ops, key, &node, uneven, compiled)
                    }
                }
                #[cfg(feature = "comparison")]
                Cache::Destroy | Cache::Free => unreachable!("only cache teardown frees a node"),
            },
            || {
                // SAFETY: Lower succeeded, so the active clone is live.
                let program = unsafe { (ops.describe)(context) };
                let local = program.variant.local;
                let whole = program.variant.whole;
                let cleanup = |pass| {
                    // SAFETY: Each synchronous pass operates on this clone
                    // between graph walks, with all borrowed handles dropped.
                    unsafe { (ops.cleanup)(program.shader, pass) }
                };
                program.variant.prepare(|step| {
                    match step.stage {
                        Stage::Partial => {
                            // SAFETY: The untouched clone retains its original ID loads.
                            return unsafe { Edit::Partial(whole).run(ops.open, context) };
                        }
                        Stage::Hoist => {
                            Cleanup::Hoist.run(cleanup);
                            // SAFETY: Cleanup left a valid graph with no
                            // outstanding cursors. Read shared size before
                            // emitting any mailboxes.
                            unsafe { ops.passes.hoist(context, &local, *program.shared, cleanup) };
                            return true;
                        }
                        Stage::Guard => {
                            // SAFETY: The private shader stays live until
                            // its guarded body has been reinserted.
                            unsafe { ops.passes.guard(context) };
                            return true;
                        }
                        Stage::Coarsen => {
                            // SAFETY: The job retains the entry point and
                            // local dimensions through all edits.
                            return unsafe { ops.passes.coarsen(context, &local, cleanup) };
                        }
                        Stage::Flush => {
                            // SAFETY: The clone has its final workgroup
                            // shape and live slice-store operands.
                            return unsafe {
                                ops.passes.flush(context, step.physical_size(), cleanup)
                            };
                        }
                        Stage::Place => {
                            // SAFETY: Read the current field after any mailbox
                            // created during hoisting and before placement.
                            let placement = key.placement(unsafe { *program.shared });
                            // SAFETY: Set the explicit layout before opening the
                            // pass. Its offset table lives through all rewrites.
                            unsafe {
                                (ops.apply)(context, step, placement.total);
                                return Edit::Place(&placement).run(ops.open, context);
                            }
                        }
                        Stage::Image | Stage::Workgroup => {
                            // SAFETY: Only native shader metadata changes here.
                            unsafe { (ops.apply)(context, step, 0) };
                        }
                    }
                    true
                })
            },
        );
        let selected = if ok {
            // SAFETY: A successful hit or compile left its live node selected.
            unsafe { *self.current }
        } else {
            ptr::null_mut()
        };
        // SAFETY: Publish once after lookup or compilation has completed.
        unsafe { *self.output = selected };
        ok
    }
}
