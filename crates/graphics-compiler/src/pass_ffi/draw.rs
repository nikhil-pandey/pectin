//! Draw bindings are live only for the current variant under the compiler lock.
//! Native code retains each table and publishes the BO and offset of a newly
//! mapped upload before the next binding can reuse the arena.

use super::{
    BUFFERS, Buffer, Textures, VertexLayout, VertexSlots, bind_vertices, bindings,
    render_param_bytes, upload_len, write_render_params,
};
use crate::render::StencilStep;
use crate::render::draw::{self, Batch, Budget, Error, Step};
use crate::resources::{Arena, Upload};
use crate::shadow::BufferPool;
use crate::texture::SLOTS;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::{self, NonNull};

type Buffers = [MaybeUninit<Buffer>; BUFFERS];

#[repr(C)]
struct Parameters {
    vertex: *const Textures,
    fragment: *const Textures,
    base_vertex: *const i32,
    width: u32,
    height: u32,
    mask: u32,
    raster: u32,
    mip_used: u32,
    tracing: bool,
}

#[repr(C)]
struct Stage {
    buffers: *const Buffers,
    textures: *const Textures,
    buffer_mask: u32,
    texture_mask: u32,
    read_only: bool,
    has_zero: bool,
}

#[repr(C)]
struct Attributes {
    indices: *const [u8; 16],
    layouts: *const [MaybeUninit<VertexLayout>; BUFFERS],
    buffers: *const Buffers,
    count: u32,
}

#[repr(C)]
struct Ops {
    stencil: unsafe extern "C" fn(*mut c_void, StencilStep),
    perform: unsafe extern "C" fn(*mut c_void, Step, u32) -> u32,
    budget: unsafe extern "C" fn(*mut c_void) -> Budget,
    parameters: unsafe extern "C" fn(*mut c_void) -> Parameters,
    trace_vertex: unsafe extern "C" fn(*mut c_void, bool),
    trace_bindings: unsafe extern "C" fn(*mut c_void, &[u8; SLOTS]),
    tables: unsafe extern "C" fn(*mut c_void) -> bool,
    arena: unsafe extern "C" fn(*mut c_void) -> Arena,
    pool: unsafe extern "C" fn() -> BufferPool,
    map: unsafe extern "C" fn(*mut c_void, Upload, u32) -> *mut c_void,
    attach: unsafe extern "C" fn(*mut c_void),
    stage: unsafe extern "C" fn(*mut c_void, bool) -> Stage,
    ubo: unsafe extern "C" fn(*mut c_void, bool, bindings::Binding, *mut c_void, u32) -> bool,
    attributes: unsafe extern "C" fn(*mut c_void) -> Attributes,
    vertex: unsafe extern "C" fn(*mut c_void, u8, u8, u32, *mut c_void),
    slots: unsafe extern "C" fn(*mut c_void, &VertexSlots) -> bool,
}

const _: () = {
    assert!(size_of::<Parameters>() == 48 && align_of::<Parameters>() == 8);
    assert!(offset_of!(Parameters, vertex) == 0 && offset_of!(Parameters, fragment) == 8);
    assert!(offset_of!(Parameters, base_vertex) == 16 && offset_of!(Parameters, width) == 24);
    assert!(offset_of!(Parameters, height) == 28 && offset_of!(Parameters, mask) == 32);
    assert!(offset_of!(Parameters, raster) == 36 && offset_of!(Parameters, mip_used) == 40);
    assert!(offset_of!(Parameters, tracing) == 44);
    assert!(size_of::<Stage>() == 32 && align_of::<Stage>() == 8);
    assert!(offset_of!(Stage, buffers) == 0 && offset_of!(Stage, textures) == 8);
    assert!(offset_of!(Stage, buffer_mask) == 16 && offset_of!(Stage, texture_mask) == 20);
    assert!(offset_of!(Stage, read_only) == 24 && offset_of!(Stage, has_zero) == 25);
    assert!(size_of::<Attributes>() == 32 && align_of::<Attributes>() == 8);
    assert!(offset_of!(Attributes, indices) == 0 && offset_of!(Attributes, layouts) == 8);
    assert!(offset_of!(Attributes, buffers) == 16 && offset_of!(Attributes, count) == 24);
    assert!(size_of::<Ops>() == 128 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, stencil) == 0 && offset_of!(Ops, perform) == 8);
    assert!(offset_of!(Ops, budget) == 16 && offset_of!(Ops, parameters) == 24);
    assert!(offset_of!(Ops, trace_vertex) == 32 && offset_of!(Ops, trace_bindings) == 40);
    assert!(offset_of!(Ops, tables) == 48 && offset_of!(Ops, arena) == 56);
    assert!(offset_of!(Ops, pool) == 64 && offset_of!(Ops, map) == 72);
    assert!(offset_of!(Ops, attach) == 80 && offset_of!(Ops, stage) == 88);
    assert!(offset_of!(Ops, ubo) == 96 && offset_of!(Ops, attributes) == 104);
    assert!(offset_of!(Ops, vertex) == 112 && offset_of!(Ops, slots) == 120);
};

// Constructed only by pectin_render_encode. No descriptor borrow crosses a
// variant acquisition, subdraw boundary or call to finish.
struct Native<'a> {
    context: *mut c_void,
    ops: &'a Ops,
}

impl Native<'_> {
    fn report(&self, error: Error) -> bool {
        // SAFETY: The context owns the writable error buffer for this draw.
        unsafe { (self.ops.perform)(self.context, Step::Report, error as u32) };
        false
    }

    fn upload(&self, bytes: u32) -> Option<NonNull<c_void>> {
        // SAFETY: The lock protects both snapshots until map consumes the
        // selected BO. New or recycled mappings are exclusively writable.
        unsafe {
            let arena = (self.ops.arena)(self.context);
            let (plan, best) = arena.plan(bytes, || (self.ops.pool)())?;
            NonNull::new((self.ops.map)(self.context, plan, best))
        }
    }

    fn bind(&self, bytes: Option<u32>, publish: impl FnOnce(*mut c_void) -> bool) -> bool {
        let Some(bytes) = bytes else {
            return publish(ptr::null_mut());
        };
        self.upload(bytes).is_some_and(|dst| publish(dst.as_ptr()))
    }

    fn parameters(&self) -> bool {
        // SAFETY: A variant is bound and the locked pass supplies live views.
        let p = unsafe { (self.ops.parameters)(self.context) };
        if p.tracing {
            // SAFETY: Trace only the current subdraw, before table allocation.
            unsafe { (self.ops.trace_vertex)(self.context, draw::trace_size(p.width, p.height)) };
            let modes = draw::trace_bindings(p.mask, p.raster, |slot| {
                // SAFETY: Only selected handles and bound dimensions are read.
                unsafe {
                    let t = (&*p.fragment)[slot].as_ptr();
                    ((*t).handle != 0).then(|| ((*t).width, (*t).height))
                }
            });
            // SAFETY: The callback only borrows the completed mode array.
            unsafe { (self.ops.trace_bindings)(self.context, &modes) };
        }

        // SAFETY: Native code owns both allocations and frees each at Finish.
        let tables = unsafe { (self.ops.tables)(self.context) };
        // Attempt the upload even if either table allocation failed.
        let block = self.upload(render_param_bytes(p.mip_used));
        let Some(block) = block.filter(|_| tables) else {
            return self.report(Error::Parameters);
        };
        // SAFETY: The upload covers the exact mask and is word aligned. The
        // immutable slots meet write_render_params' initialization contract.
        // Publish the mapping to the tables only after the write completes.
        unsafe {
            write_render_params(
                block.as_ptr().cast(),
                *p.base_vertex,
                p.mip_used,
                &*p.vertex,
                &*p.fragment,
            );
            (self.ops.attach)(self.context);
        }
        true
    }

    fn stage(&self, vertex: bool) -> bool {
        // SAFETY: Sample the shared zero binding anew after each stage.
        // Only the live descriptor arrays are borrowed. The pass, mappings
        // and writable UBO table are disjoint from both.
        let (s, buffers, textures) = unsafe {
            let s = (self.ops.stage)(self.context, vertex);
            let (buffers, textures) = (&*s.buffers, &*s.textures);
            (s, buffers, textures)
        };
        let stage = bindings::Stage {
            buffers: s.buffer_mask,
            textures: s.texture_mask,
            vertex,
            read_only: s.read_only,
            has_zero: s.has_zero,
        };
        let status = stage.bind(
            // SAFETY: Only selected buffers need the pointer and active length.
            |slot| unsafe { upload_len(&buffers[slot]) }.unwrap_or(0),
            // SAFETY: Only selected buffers without an upload need a handle.
            |slot| unsafe { (*buffers[slot].as_ptr()).handle != 0 },
            |slot| {
                let t = &textures[slot];
                // SAFETY: Only selected slots need an initialized handle.
                if unsafe { (*t.as_ptr()).handle } == 0 {
                    return None;
                }
                // SAFETY: Bound descriptors supply all the texture span inputs.
                let t = unsafe { t.assume_init_ref() };
                Some(bindings::TextureFlags {
                    clean: t.gpu_clean != 0,
                    owned: t.owned_bo != 0,
                    span: t.source_span(),
                })
            },
            |binding, bytes, span| {
                self.bind(bytes, |dst| {
                    // SAFETY: The selected binding names a valid UBO and slot.
                    // Only upload and allocate-zero consume the fresh mapping.
                    unsafe { (self.ops.ubo)(self.context, vertex, binding, dst, span) }
                })
            },
        );
        match status {
            bindings::Status::Ready => true,
            bindings::Status::UploadFailed => self.report(Error::Upload),
            bindings::Status::WrapFailed => self.report(Error::Wrap),
        }
    }

    fn vertices(&self) -> bool {
        // SAFETY: The native vertex step prepared the index and raster state.
        // Pipeline attributes and selected source descriptors are immutable.
        let (count, indices, layouts, buffers) = unsafe {
            let a = (self.ops.attributes)(self.context);
            (a.count, &*a.indices, &*a.layouts, &*a.buffers)
        };
        let bind = |buffer, slot, stride, bytes: u32| {
            self.bind((bytes != 0).then_some(bytes), |dst| {
                // SAFETY: Only validated slots reach this callback. A non-null
                // mapping has room for the selected buffer's entire upload.
                unsafe { (self.ops.vertex)(self.context, buffer, slot, stride, dst) };
                true
            })
        };
        // SAFETY: Selected layouts and buffers supply the fields read by
        // bind_vertices. Even on failure publish the completed prefix.
        unsafe {
            let slots = bind_vertices(count, indices, layouts, buffers, bind);
            (self.ops.slots)(self.context, &slots)
        }
    }
}

/// # Safety
/// mfcs_render.h requires synchronous, non-unwinding callbacks and a live
/// context across waits and splits. Between lock and finish keep all views
/// valid and immutable, including selected stage and vertex descriptors and
/// the parameter inputs required by write_render_params. Exclusive, aligned
/// mappings must cover each successful plan and remain live through encoding.
// SAFETY: Sole implementation of pectin_render_encode in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_encode(batch: Batch, context: *mut c_void, ops: &Ops) -> bool {
    let native = Native { context, ops };
    batch.run(
        // SAFETY: Called only for active stencil output, before a subdraw.
        |step| unsafe { (ops.stencil)(context, step) },
        |step, arg| match step {
            Step::Params => native.parameters().into(),
            Step::BindVertex => native.stage(true).into(),
            Step::BindFragment => native.stage(false).into(),
            Step::Vertices => {
                // SAFETY: Prepare indexed drawing before visiting any attributes.
                let ready = unsafe { (ops.perform)(context, Step::Vertices, arg) };
                (ready != 0 && native.vertices()).into()
            }
            // SAFETY: Native steps run serially with no outstanding borrows.
            _ => unsafe { (ops.perform)(context, step, arg) },
        },
        // SAFETY: Sample a bound draw and valid variant under the lock.
        || unsafe { (ops.budget)(context) },
    )
}
