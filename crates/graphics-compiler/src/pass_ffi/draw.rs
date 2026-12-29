//! Draw bindings are live only for the current variant under the compiler lock.
//! Native code retains each table and publishes the BO and offset of a newly
//! mapped upload before the next binding can reuse the arena.

mod state;

use super::finish;
use super::{
    BUFFERS, Buffer, Textures, VertexLayout, VertexSlots, bind_vertices, bindings,
    render_param_bytes, upload_len, write_render_params,
};
use crate::render::StencilStep;
use crate::render::draw::{self, Batch, Budget, Error, Step};
use crate::render::{DrawTarget, raster};
use crate::render_ffi::variants;
use crate::resources::FixedLayout;
use crate::resources::{Arena, Upload};
use crate::shadow::BufferPool;
use crate::texture::SLOTS;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::{self, NonNull};
use state::{Frame, Inputs};

type Buffers = [MaybeUninit<Buffer>; BUFFERS];

#[repr(C)]
struct Ops {
    stencil: unsafe extern "C" fn(*mut c_void, StencilStep),
    perform: unsafe extern "C" fn(*mut c_void, Step, u32) -> u32,
    budget: unsafe extern "C" fn(*mut c_void) -> Budget,
    inputs: unsafe extern "C" fn(*mut c_void) -> Inputs,
    trace_vertex: unsafe extern "C" fn(*mut c_void, bool),
    trace_bindings: unsafe extern "C" fn(*mut c_void, &[u8; SLOTS]),
    tables: unsafe extern "C" fn(*mut c_void) -> bool,
    arena: unsafe extern "C" fn(*mut c_void) -> Arena,
    pool: unsafe extern "C" fn() -> BufferPool,
    map: unsafe extern "C" fn(*mut c_void, Upload, u32) -> *mut c_void,
    attach: unsafe extern "C" fn(*mut c_void),
    ubo: unsafe extern "C" fn(*mut c_void, bool, bindings::Binding, *mut c_void, u32) -> bool,
    targets: unsafe extern "C" fn(*mut c_void, &[DrawTarget; 8], Option<&[u8; 256]>) -> u32,
    viewport: unsafe extern "C" fn(
        *mut c_void,
        &raster::Viewport,
        Option<&raster::DepthStencil>,
        Option<&raster::StencilFaces>,
    ),
    counter: unsafe extern "C" fn(*mut c_void, u32, crate::pass::Counter) -> bool,
    raster: unsafe extern "C" fn(*mut c_void, raster::Raster),
    vertex: unsafe extern "C" fn(*mut c_void, u8, u8, u32, *mut c_void),
    slots: unsafe extern "C" fn(*mut c_void, &VertexSlots) -> bool,
    fixed: unsafe extern "C" fn(*mut c_void, u32, FixedLayout),
    split: unsafe extern "C" fn(*mut c_void, bool, &mut bool) -> *mut c_void,
    completion: &'static finish::Ops,
    variants: &'static variants::Ops,
    selection: unsafe extern "C" fn(*mut c_void) -> variants::Draw,
}

const _: () = {
    assert!(size_of::<Ops>() == 184 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, stencil) == 0 && offset_of!(Ops, perform) == 8);
    assert!(offset_of!(Ops, budget) == 16 && offset_of!(Ops, inputs) == 24);
    assert!(offset_of!(Ops, trace_vertex) == 32 && offset_of!(Ops, trace_bindings) == 40);
    assert!(offset_of!(Ops, tables) == 48 && offset_of!(Ops, arena) == 56);
    assert!(offset_of!(Ops, pool) == 64 && offset_of!(Ops, map) == 72);
    assert!(offset_of!(Ops, attach) == 80 && offset_of!(Ops, ubo) == 88);
    assert!(offset_of!(Ops, targets) == 96 && offset_of!(Ops, viewport) == 104);
    assert!(offset_of!(Ops, counter) == 112 && offset_of!(Ops, raster) == 120);
    assert!(offset_of!(Ops, vertex) == 128 && offset_of!(Ops, slots) == 136);
    assert!(offset_of!(Ops, fixed) == 144 && offset_of!(Ops, split) == 152);
    assert!(offset_of!(Ops, completion) == 160 && offset_of!(Ops, variants) == 168);
    assert!(offset_of!(Ops, selection) == 176);
};

// Constructed only by pectin_render_encode. No descriptor borrow crosses a
// variant acquisition, subdraw boundary or call to finish.
struct Native<'a> {
    context: *mut c_void,
    ops: &'a Ops,
}

impl Native<'_> {
    fn perform(&self, step: Step, arg: u32) -> u32 {
        // SAFETY: Native steps run serially with no outstanding borrows.
        unsafe { (self.ops.perform)(self.context, step, arg) }
    }

    fn report(&self, error: Error) -> bool {
        self.perform(Step::Report, error as u32);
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

    fn parameters(&self, p: &Inputs) -> bool {
        if p.tracing {
            // SAFETY: Trace only the current subdraw, before table allocation.
            unsafe { (self.ops.trace_vertex)(self.context, draw::trace_size(p.width, p.height)) };
            let modes = draw::trace_bindings(p.fragment_textures, p.raster, |slot| {
                // SAFETY: Only selected handles and bound dimensions are read.
                unsafe {
                    let t = (*p.state).fs.textures[slot].as_ptr();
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
                (*p.draw).base_vertex,
                p.mip_used,
                &(*p.state).vs.textures,
                &(*p.state).fs.textures,
            );
            (self.ops.attach)(self.context);
        }
        true
    }

    fn stage(&self, p: &Inputs, vertex: bool) -> bool {
        // SAFETY: Lend only the descriptors of this stage. Read the shared
        // zero binding again after vertex uploads may have created it.
        let (buffers, textures, has_zero) = unsafe {
            let stage = if vertex {
                &(*p.state).vs
            } else {
                &(*p.state).fs
            };
            (&stage.buffers, &stage.textures, !(*p.zero).is_null())
        };
        let stage = bindings::Stage {
            buffers: if vertex {
                p.vertex_buffers
            } else {
                p.fragment_buffers
            },
            textures: if vertex {
                p.vertex_textures
            } else {
                p.fragment_textures
            },
            vertex,
            read_only: if vertex {
                p.vertex_read_only
            } else {
                p.fragment_read_only
            },
            has_zero,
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

    fn vertices(&self, p: &Inputs) -> bool {
        // SAFETY: The native vertex step prepared the index. Publish raster
        // state before the first binding, including on a later upload failure.
        unsafe { (self.ops.raster)(self.context, p.raster()) };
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
            let slots = bind_vertices(
                p.attributes,
                &*p.indices,
                &*p.layouts,
                &(*p.state).vs.buffers,
                bind,
            );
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
    let mut frame = None;
    let mut selection = None;
    batch.run(
        // SAFETY: Called only for active stencil output, before a subdraw.
        |step| unsafe { (ops.stencil)(context, step) },
        |step, arg| {
            match step {
                Step::Prepare => {
                    // SAFETY: A nonempty subdraw owns this projection through
                    // variant selection, with no global lock held yet.
                    let draw = unsafe { (ops.selection)(context) };
                    // SAFETY: Both stage views stay live until selection ends.
                    let ok = unsafe { draw.prepare(ops.variants) };
                    selection = Some(draw);
                    return ok.into();
                }
                Step::ValuesVariant | Step::GeneralVariant => {
                    let specialized = matches!(step, Step::ValuesVariant);
                    return selection
                        .as_ref()
                        .is_some_and(|draw| {
                            // SAFETY: Only a successful Prepare reaches selection.
                            unsafe { draw.select(ops.variants, specialized) }
                        })
                        .into();
                }
                Step::Lock => selection = None,
                Step::SplitResources | Step::SplitList => {
                    let mut prepare = false;
                    // SAFETY: The draw owns a fresh completion context.
                    // No job or target borrows survive across the split.
                    let job = unsafe {
                        let job = (ops.split)(
                            context,
                            matches!(step, Step::SplitResources),
                            &mut prepare,
                        );
                        finish::Native::new(job, ops.completion)
                    };
                    return job.split(prepare).into();
                }
                Step::Params => {
                    frame = Frame::begin(&native);
                    return frame.is_some().into();
                }
                Step::Finish => frame = None,
                _ => {}
            }
            if let Some(active) = &mut frame {
                active.step(&native, step, arg)
            } else {
                native.perform(step, arg)
            }
        },
        // SAFETY: Sample a bound draw and valid variant under the lock.
        || unsafe { (ops.budget)(context) },
    )
}
