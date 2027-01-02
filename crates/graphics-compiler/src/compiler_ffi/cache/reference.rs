//! Original variant lookup and pass order from graphics/compiler/mfcs.c
//! at e9054f9 through tests/graphics/variant_reference.inc at 7f3d61e7.
//! Keep the list, failure timing, diagnostics and shader edits independent
//! of pipeline::request and Variant::prepare.
use super::{
    CleanupPass, Edit, Entry, Node, Ops, Request, VariantKey, now_ns, pipeline, record_setup,
    snprintf,
};
use crate::coarsen_ffi::analysis;
use crate::compiler::{image_end, place};
use crate::nir_ffi;
use crate::texture::format;
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr;

#[repr(C)]
struct Fields {
    shader: *mut c_void,
    shared: *mut u32,
    physical: *mut [u16; 3],
    uneven: *mut bool,
    mask: *const u32,
    flush: bool,
    buffers: u32,
    base: u32,
    pixel_bytes: u32,
}

const _: () = {
    assert!(size_of::<Fields>() == 56 && align_of::<Fields>() == 8);
    assert!(offset_of!(Fields, shader) == 0 && offset_of!(Fields, shared) == 8);
    assert!(offset_of!(Fields, physical) == 16 && offset_of!(Fields, uneven) == 24);
    assert!(offset_of!(Fields, mask) == 32 && offset_of!(Fields, flush) == 40);
    assert!(offset_of!(Fields, buffers) == 44 && offset_of!(Fields, base) == 48);
    assert!(offset_of!(Fields, pixel_bytes) == 52);
};

// SAFETY: compiler_abi.c projects native fields in one exclusive job.
// The explicit-layout flag is a Mesa bitfield and needs a native setter.
unsafe extern "C" {
    fn pectin_cs_fixture_fields(context: *mut c_void) -> Fields;
    fn pectin_variant_explicit(shader: *mut c_void);
}

pub(in crate::compiler_ffi) fn forbidden(
    keys: &[u8; 16],
    exact: u32,
    writes: u32,
    raster: u32,
) -> u32 {
    let mut memory = 0;
    for (slot, &key) in keys.iter().enumerate() {
        if exact & (1 << slot) != 0
            && key != 0
            && format::from_key(key).is_some_and(|f| f.inexact != 0)
        {
            memory |= 1 << slot;
        }
    }
    writes | memory | raster
}

impl Request {
    /// # Safety
    /// The offline comparison owns a cache with a stable native context,
    /// key, diagnostic buffer and private template. Its capture consumes
    /// the newly lowered shader exactly once before the call returns.
    pub(in crate::compiler_ffi) unsafe fn reference(
        self,
        key: &VariantKey,
        ops: &Ops,
        capture: impl FnOnce(*mut c_void, u32),
    ) -> Entry {
        // SAFETY: The complete keys have a checked, padding-free layout.
        // The caller pins the list even for entries that failed to compile.
        unsafe {
            let mut entry = *self.head;
            let bytes = &*ptr::from_ref(key).cast::<pipeline::Key>();
            while !entry.is_null() {
                let node = entry.cast::<Node>();
                if &*(&raw const (*node).key).cast::<pipeline::Key>() == bytes {
                    if (*node).compiled {
                        return entry;
                    }
                    snprintf(
                        self.error,
                        self.capacity,
                        c"%s: this binding/threadgroup combination failed to compile earlier"
                            .as_ptr(),
                        self.name,
                    );
                    return ptr::null_mut();
                }
                entry = (*node).next;
            }
        }

        let start = now_ns();
        let context = self.context;
        // SAFETY: Allocate a zeroed variant with a copy of the full key.
        // As in the reference, link it before any operation can fail.
        let node = unsafe {
            let node = Node::allocate(key);
            if node.is_null() {
                return ptr::null_mut();
            }
            *self.current = node.cast();
            (*node).next = *self.head;
            *self.head = node.cast();
            *self.count += 1;
            node
        };
        let mask = forbidden(&key.formats, self.exact, self.writes, key.raster_reads);
        // SAFETY: The native adapter clones the retained template and
        // initializes the lower context. The reference also runs the real
        // texture lowering, hoist, coarsening, flush and divergence passes.
        let fields = unsafe {
            assert!((ops.lower)(context, mask));
            let ok = nir_ffi::textures(ops.open, context, nir_ffi::Kind::Compute);
            let fields = pectin_cs_fixture_fields(context);
            if !ok {
                (analysis::operations().release)(fields.shader);
                (ops.log)(c"mfcs: %s: %s".as_ptr(), self.name, self.error);
                return ptr::null_mut();
            }
            fields
        };
        // SAFETY: The request retains the clone and all metadata addresses
        // while it runs every pass. Rejecting a variant releases only its
        // shader and keeps the failed cache record linked for the next hit.
        unsafe {
            if !self.prepare_reference(key, ops, &fields) {
                (analysis::operations().release)(fields.shader);
                return ptr::null_mut();
            }
            *fields.uneven = analysis::operations().uneven(context, ops.cleanup);
            record_setup(0, now_ns().wrapping_sub(start));
            capture(fields.shader, *fields.mask);
            (*node).compiled = true;
        }
        let [x, y, z] = key.local;
        let bounded = if key.bounded != 0 { c" bounded" } else { c"" };
        let coarsened = if key.coarsened != 0 {
            c" coarsened"
        } else {
            c""
        };
        // SAFETY: Capture consumes the shader. These remaining fields all
        // belong to the live cache node, pipeline and immutable request.
        unsafe {
            let loops = if *fields.uneven {
                c", uneven loops"
            } else {
                c""
            };
            let (shared, instructions) = (*node).program.counts();
            (ops.log)(
                c"mfcs: %s variant #%u: local %ux%ux%u%s%s (ib %ux%u, shared %u B, tmu %u) -> %u QPU instructions%s".as_ptr(),
                self.name, *self.count, x, y, z, bounded.as_ptr(), coarsened.as_ptr(),
                u32::from(key.width), u32::from(key.height), shared, (*node).unit_count, instructions, loops.as_ptr(),
            );
        }
        node.cast()
    }

    unsafe fn prepare_reference(&self, key: &VariantKey, ops: &Ops, fields: &Fields) -> bool {
        use CleanupPass::*;
        let context = self.context;
        // SAFETY: The clone is live through preparation. Each complete
        // traversal drops its handles before the next cleanup can run.
        let cleanup = |pass| unsafe { (ops.cleanup)(fields.shader, pass) };
        // SAFETY: All inputs come from the current key and the native
        // fields of the same private shader. No passes run concurrently.
        unsafe {
            if key.local != key.whole {
                Edit::Partial(key.whole).reference(ops.open, context);
            }
            if fields.pixel_bytes != 0 && key.width != 0 && key.height != 0 {
                *fields.shared = image_end(
                    fields.base,
                    key.width.into(),
                    key.height.into(),
                    fields.pixel_bytes,
                );
            }
            if fields.flush && key.bounded == 0 {
                loop {
                    let mut progress = false;
                    for pass in [RemovePhis, ConstantFolding, DeadControlFlow, DeadCode] {
                        progress |= cleanup(pass);
                    }
                    if !progress {
                        break;
                    }
                }
                cleanup(RemoveDeadVariables);
                ops.passes
                    .hoist(context, &key.local, *fields.shared, cleanup);
            }
            if key.bounded != 0 && key.coarsened == 0 {
                ops.passes.reference_guard(context);
            }
            if key.coarsened != 0 {
                if !ops.passes.coarsen_graph(context, &key.local, cleanup) {
                    let [x, y, z] = key.local;
                    snprintf(
                        self.error,
                        self.capacity,
                        c"%s: workgroup coarsening failed (local %ux%ux%u)".as_ptr(),
                        self.name,
                        x,
                        y,
                        z,
                    );
                    (ops.log)(c"mfcs: %s".as_ptr(), self.error);
                    return false;
                }
                *fields.physical = [256, 1, 1];
            } else {
                *fields.physical = key.local.map(|axis| axis as u16);
            }
            if fields.flush {
                let size = (*fields.physical).into_iter().map(u32::from).product();
                if !ops.passes.flush(context, size, cleanup) {
                    (ops.log)(c"mfcs: %s: %s".as_ptr(), self.name, self.error);
                    return false;
                }
            }
            if fields.buffers != 0 {
                let layout = place(*fields.shared, &key.lengths);
                *fields.shared = layout.total;
                pectin_variant_explicit(fields.shader);
                if !Edit::Place(&layout).reference(ops.open, context) {
                    snprintf(
                        self.error,
                        self.capacity,
                        c"%s: a threadgroup buffer offset was not resolved".as_ptr(),
                        self.name,
                    );
                    (ops.log)(c"mfcs: %s".as_ptr(), self.error);
                    return false;
                }
            }
            if *fields.shared > 0 {
                Edit::Pack.reference(ops.open, context);
            }
        }
        true
    }
}
