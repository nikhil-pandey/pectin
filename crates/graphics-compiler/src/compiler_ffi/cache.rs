//! One locked cache request, including any lowering of the newly inserted
//! variant. Mesa owns the clone and its current shared-memory requirement.

#[cfg(native_variant_test)]
pub(super) mod reference;

use super::{VariantKey, calloc, free, metadata::Storage, snprintf, startup};
use crate::coarsen_ffi::{analysis, instructions::Edit, passes::Context};
use crate::compiler::pipeline::{self, Cache};
use crate::compiler::variant::{Cleanup, CleanupPass, Stage, Variant};
use crate::nir_ffi::ShaderPrefix;
use crate::texture::{access::Fetches, tmu::Unit};
use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use pectin_graphics_v3d::compiler::{ComputeStage, ComputeStorage, now_ns, record_setup};

// SAFETY: Sole process-wide cache writer switch from mfcs.h.
#[unsafe(no_mangle)]
extern "C" fn mfcs_write_cache_behind() {
    pectin_graphics_v3d::compiler::write_cache_behind();
}

type Entry = *mut c_void;

#[repr(C)]
pub(super) struct Node {
    pub(super) us_per_group: f32,
    pub(super) peak_us: f32,
    pub(super) uneven: bool,
    pub(super) key: VariantKey,
    pub(super) program: ComputeStorage,
    pub(super) units: [Unit; 16],
    pub(super) fetches: Fetches,
    pub(super) unit_count: u32,
    compiled: bool,
    next: Entry,
}

impl Node {
    fn allocate(key: &VariantKey) -> *mut Self {
        // SAFETY: calloc supplies one aligned, zeroed node. Copy the entire
        // immutable key before publishing it, leaving failed records uncompiled.
        unsafe {
            let entry = calloc(1, size_of::<Self>()).cast::<Self>();
            if !entry.is_null() {
                ptr::copy_nonoverlapping(key, &raw mut (*entry).key, 1);
            }
            entry
        }
    }
}

/// # Safety
/// Enter unlocked with null or an exclusively retired pipeline. All jobs
/// have finished with its compiled programs and its device is still live.
pub(crate) unsafe fn destroy_pipeline(pipeline: *mut c_void) {
    if pipeline.is_null() {
        return;
    }
    // SAFETY: The compiler lock pins the device and the acyclic list. Save
    // each successor before releasing the program and its calloc allocation.
    let template = unsafe {
        startup::locked(|state| {
            let storage = pipeline.cast::<Storage>();
            let mut head = (*storage).variants;
            pipeline::release(
                || {
                    if head.is_null() {
                        return None;
                    }
                    let node = head.cast::<Node>();
                    head = (*node).next;
                    Some((node, &raw mut (*node).program, (*node).compiled))
                },
                |program| (*program).release(state.device),
                |node| free(node.cast()),
            );
            (*storage).metadata.template
        })
    };
    // SAFETY: The list is gone. Only this caller owns the template and
    // pipeline, so both can be released outside the lock in that order.
    unsafe {
        crate::nir_ffi::ralloc_free(template);
        free(pipeline);
    }
}

/// # Safety
/// Supply null or the final owner of a retired pipeline, as in destroy_pipeline.
// SAFETY: Sole Metal compute pipeline destructor declared by mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_destroy(pipeline: *mut c_void) {
    // SAFETY: The caller transfers the pipeline after its final dispatch.
    unsafe { destroy_pipeline(pipeline) };
}

/// Mesa lowering and traversal fields for one locked variant request.
#[repr(C, align(8))]
pub(super) struct Cursor(MaybeUninit<crate::coarsen_ffi::passes::Context<'static>>);

const _: () = assert!(size_of::<Cursor>() == 344 && align_of::<Cursor>() == 8);

// SAFETY: compiler_abi.c supplies the fixed Mesa pass table and initializes
// the retained native cursor for the duration of this lookup only.
unsafe extern "C" {
    static pectin_cs_cache_ops: Ops;
    fn pectin_variant_explicit(shader: *mut c_void);
    fn pectin_cs_request(
        cursor: *mut Cursor,
        pipeline: *mut c_void,
        key: &VariantKey,
        error: *mut c_char,
        capacity: usize,
        output: *mut Entry,
    ) -> Request;
}

pub(crate) fn operations() -> &'static Ops {
    // SAFETY: The table is immutable and contains only static callbacks.
    unsafe { &pectin_cs_cache_ops }
}

impl Cursor {
    pub(super) fn new() -> Self {
        Self(MaybeUninit::zeroed())
    }

    /// # Safety
    /// Keep this cursor stationary and exclusive until resolution ends.
    /// Lend the locked pipeline, immutable key and disjoint writable
    /// diagnostic and result slots for the same interval.
    pub(super) unsafe fn request(
        &mut self,
        pipeline: *mut c_void,
        key: &VariantKey,
        error: *mut c_char,
        capacity: usize,
        output: *mut Entry,
    ) -> Request {
        // SAFETY: The caller retains each loan through this request.
        unsafe { pectin_cs_request(self, pipeline, key, error, capacity, output) }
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

#[repr(C)]
pub(crate) struct Ops {
    pub(crate) cleanup: unsafe extern "C" fn(*mut c_void, CleanupPass) -> bool,
    pub(crate) passes: &'static crate::coarsen_ffi::passes::Ops,
    target: unsafe extern "C" fn(*mut c_void, bool) -> ComputeStage,
    open: crate::nir_ffi::Open,
    lower: unsafe extern "C" fn(*mut c_void, u32) -> bool,
    log: unsafe extern "C" fn(*const c_char, ...),
}

const _: () = {
    assert!(size_of::<Node>() == 696 && align_of::<Node>() == 8);
    assert!(offset_of!(Node, us_per_group) == 0 && offset_of!(Node, peak_us) == 4);
    assert!(offset_of!(Node, uneven) == 8 && offset_of!(Node, key) == 12);
    assert!(offset_of!(Node, program) == 576 && offset_of!(Node, units) == 640);
    assert!(offset_of!(Node, fetches) == 672 && offset_of!(Node, unit_count) == 680);
    assert!(offset_of!(Node, compiled) == 684 && offset_of!(Node, next) == 688);
    assert!(size_of::<Request>() == 80 && align_of::<Request>() == 8);
    assert!(offset_of!(Request, context) == 0 && offset_of!(Request, current) == 8);
    assert!(offset_of!(Request, output) == 16 && offset_of!(Request, head) == 24);
    assert!(offset_of!(Request, count) == 32 && offset_of!(Request, name) == 40);
    assert!(offset_of!(Request, error) == 48 && offset_of!(Request, capacity) == 56);
    assert!(offset_of!(Request, failed) == 64 && offset_of!(Request, exact) == 72);
    assert!(offset_of!(Request, writes) == 76);
    assert!(size_of::<Ops>() == 48 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, cleanup) == 0 && offset_of!(Ops, passes) == 8);
    assert!(offset_of!(Ops, target) == 16 && offset_of!(Ops, open) == 24);
    assert!(offset_of!(Ops, lower) == 32 && offset_of!(Ops, log) == 40);
};

impl Request {
    /// # Safety
    /// The compiler lock pins this freshly inserted entry. The backend has
    /// consumed the shader and initialized the program fields on success.
    unsafe fn publish(
        &self,
        ops: &Ops,
        key: &VariantKey,
        node: *mut Node,
        uneven: bool,
        ok: bool,
    ) -> bool {
        let [x, y, z] = key.local;
        // SAFETY: Only this request can publish the result. A failed node
        // stays linked, so lookup can reject the same key without recompiling.
        unsafe { (*node).compiled = ok };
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
            let (shared, instructions) = (*node).program.counts();
            (ops.log)(
                c"mfcs: %s variant #%u: local %ux%ux%u%s%s (ib %ux%u, shared %u B, tmu %u) -> %u QPU instructions%s".as_ptr(),
                self.name, *self.count, x, y, z, bounded.as_ptr(), coarsened.as_ptr(),
                u32::from(key.width), u32::from(key.height), shared, (*node).unit_count, instructions, loops.as_ptr(),
            );
        }
        true
    }

    /// # Safety
    /// Hold the compiler lock throughout. Each cursor result denotes a live
    /// immutable key. Current tracks the cursor or new record and output is
    /// an exclusive, disjoint slot. Lend a terminated name and separate
    /// diagnostic storage. The head and count remain writable through insertion.
    /// Keep the node even on failure. The cursor retains the private
    /// shader clone until Compile or Discard.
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
        let cursor = context.cast::<Context<'_>>();
        // SAFETY: The checked layout of VariantKey has no padding. The
        // comparison includes all explicit reserved bytes of sampler keys.
        let bytes = unsafe { &*ptr::from_ref(key).cast::<pipeline::Key>() };
        let mut start = 0;
        let mut node = ptr::null_mut::<Node>();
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
                unsafe {
                    let candidate = entry.cast::<Node>();
                    entry = (*candidate).next;
                    let key = &*(&raw const (*candidate).key).cast::<pipeline::Key>();
                    Some((key, (*candidate).compiled))
                }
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
                    node = Node::allocate(key);
                    // SAFETY: Publish the cursor first and commit the new
                    // head only on success, before any lowering can fail.
                    unsafe {
                        *self.current = node.cast();
                        if node.is_null() {
                            return false;
                        }
                        (*node).next = *self.head;
                        *self.head = node.cast();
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
                        crate::nir_ffi::ralloc_free((*cursor).shader);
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
                    unsafe { (*(*cursor).shader.cast::<ShaderPrefix>()).shared != 0 }
                }
                Cache::Pack => {
                    // SAFETY: The shared clone is exclusively owned until Compile.
                    unsafe { Edit::Pack.run(ops.open, context) }
                }
                Cache::Compile => {
                    // SAFETY: All lowering and packing has completed. Validate
                    // the variant and analyze a private clone of its template.
                    let uneven = unsafe { analysis::uneven(context, ops.cleanup) };
                    record_setup(0, now_ns().wrapping_sub(start));
                    // SAFETY: The backend consumes this clone even on failure.
                    // Only this request writes the newly inserted node.
                    unsafe {
                        let target = (ops.target)(context, uneven);
                        #[cfg(all(native_pipeline_test, feature = "comparison"))]
                        crate::pipeline_test::partial_groups::capture(&target);
                        let compiled = compile(target);
                        self.publish(ops, key, node, uneven, compiled)
                    }
                }
            },
            || {
                // SAFETY: The pipeline stays locked and its immutable metadata
                // remains live. Read the flush flag after texture lowering.
                let (shader, variant) = unsafe {
                    let info = &(*(*cursor).pipeline).info;
                    let variant = Variant::from_key(
                        key,
                        info.imageblock_shared_base(),
                        info.imageblock_pixel_bytes(),
                        (*cursor).lower.has_flush(),
                        info.threadgroup_mask() != 0,
                    );
                    ((*cursor).shader, variant)
                };
                let fields = shader.cast::<ShaderPrefix>();
                let local = variant.local;
                let whole = variant.whole;
                let cleanup = |pass| {
                    // SAFETY: Each synchronous pass operates on this clone
                    // between graph walks, with all borrowed handles dropped.
                    unsafe { (ops.cleanup)(shader, pass) }
                };
                variant.prepare(|step| {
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
                            unsafe { ops.passes.hoist(shader, &local, (*fields).shared, cleanup) };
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
                            let placement = key.placement(unsafe { (*fields).shared });
                            // SAFETY: Set the explicit layout before opening the
                            // pass. Its offset table lives through all rewrites.
                            unsafe {
                                (*fields).shared = placement.total;
                                pectin_variant_explicit(shader);
                                return Edit::Place(&placement).run(ops.open, context);
                            }
                        }
                        Stage::Image => {
                            // SAFETY: The current request owns the clone exclusively.
                            unsafe { (*fields).shared = step.image_end };
                        }
                        Stage::Workgroup => {
                            // SAFETY: The checked Mesa field holds three 16-bit axes.
                            unsafe { (*fields).workgroup = step.physical };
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
