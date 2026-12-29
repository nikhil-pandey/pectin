//! render.h operations. A native frame keeps the client draw live. The
//! encoder holds the mapped stream addresses and optional tiled surface.

#[cfg(not(feature = "comparison"))]
use super::inputs::Source;
use super::{Draw, Native, Operations, SourceDraw};
use crate::batch::SurfaceRef;
use crate::display::Target;
use crate::draw_plan::{Action, Bindings, Inputs, Plan, Room};
use crate::draw_plan_ffi::DrawJob;
use crate::drawing::render::{self, Renderer};
use crate::drawing::{BlurCopy, Bound, Failure, Stages};
use crate::geometry::{Crop, Rect};
#[cfg(not(feature = "comparison"))]
use crate::order::Jobs;
use crate::params::Params;
use crate::pipeline::Pipeline;
use crate::schedule::Pending;
use crate::stage::Raster;
use crate::storage::{Buffer, Handle, Selected, StreamBuffers};
use crate::validation::Surface;
use crate::validation::presentation::{Color, Quad};
use core::ffi::c_void;
#[cfg(not(feature = "comparison"))]
use core::mem::MaybeUninit;
use core::ptr::NonNull;
#[cfg(feature = "comparison")]
use core::ptr::null_mut;

type Frame = *mut c_void;
type Device = *mut c_void;

#[repr(C)]
struct Blur {
    device: Device,
    slot: unsafe extern "C" fn() -> *mut Option<NonNull<Buffer>>,
    #[cfg(feature = "comparison")]
    create: unsafe extern "C" fn(
        Device,
        u32,
        *const core::ffi::c_char,
        bool,
    ) -> Option<NonNull<Buffer>>,
    #[cfg(feature = "comparison")]
    destroy: unsafe extern "C" fn(Device, NonNull<Buffer>),
    #[cfg(feature = "comparison")]
    prepare:
        unsafe extern "C" fn(Frame, &Bound, Crop, u32, NonNull<Buffer>, &mut *mut Params) -> Handle,
    #[cfg(feature = "comparison")]
    submit: unsafe extern "C" fn(Frame) -> bool,
}

impl Blur {
    /// # Safety
    /// Hold the device live and retain the new allocation until the last
    /// GPU use. Only the GPU writes this UIF buffer, so it needs no pre-sync.
    unsafe fn allocate(&self, bytes: u32) -> Option<NonNull<Buffer>> {
        let name = c"mfws_blur";
        #[cfg(feature = "comparison")]
        // SAFETY: The fixture supplies its own device and allocation pair.
        let bo = unsafe { (self.create)(self.device, bytes, name.as_ptr(), false) }?;
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The device owns the backend and allocates an unmapped BO.
        let bo = NonNull::new(unsafe {
            crate::v3d::create_buffer(self.device, bytes, name, false).cast::<Buffer>()
        })?;
        // SAFETY: Allocation transfers exclusive ownership to this slot.
        unsafe { (*bo.as_ptr()).no_sync = true };
        Some(bo)
    }

    /// # Safety
    /// Return the slot's exclusive BO after its previous user retired.
    unsafe fn release(&self, bo: NonNull<Buffer>) {
        #[cfg(feature = "comparison")]
        // SAFETY: Return the allocation to the matching fixture.
        unsafe {
            (self.destroy)(self.device, bo)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The slot relinquishes its allocation on the same device.
        unsafe {
            crate::v3d::destroy_buffer(self.device, bo.as_ptr().cast())
        }
    }
}

#[repr(C)]
pub(super) struct Commands<'a> {
    pub(super) textures: &'a Operations<'a>,
    #[cfg(feature = "comparison")]
    switch: unsafe extern "C" fn(Frame, bool, bool, &mut [SurfaceRef; 2]),
    #[cfg(not(feature = "comparison"))]
    fields: unsafe extern "C" fn(Draw) -> super::inputs::Inputs,
    #[cfg(feature = "comparison")]
    raster: unsafe extern "C" fn(Draw, u32) -> Raster,
    #[cfg(not(feature = "comparison"))]
    raster: unsafe extern "C" fn(Draw) -> crate::stage::Draw,
    #[cfg(feature = "comparison")]
    settings: unsafe extern "C" fn(Draw, &Stages, i32, i32) -> Pipeline,
    #[cfg(feature = "comparison")]
    crop: unsafe extern "C" fn(Draw, &mut Crop) -> bool,
    #[cfg(not(feature = "comparison"))]
    blur_source: unsafe extern "C" fn(Draw) -> crate::geometry::BlurSource,
    #[cfg(feature = "comparison")]
    keys: unsafe extern "C" fn(Frame, &mut u32, &mut bool) -> u64,
    #[cfg(feature = "comparison")]
    pipeline: unsafe extern "C" fn(u64) -> Handle,
    #[cfg(not(feature = "comparison"))]
    pipelines: &'a crate::pipeline_ffi::Pipelines,
    job: &'a DrawJob,
    #[cfg(feature = "comparison")]
    emit: unsafe extern "C" fn(Frame, &Raster, &Bound, &Selected, u32, u64, &mut Rect) -> u32,
    #[cfg(not(feature = "comparison"))]
    parameters: unsafe extern "C" fn(
        Frame,
        &Raster,
        &Bound,
        u64,
        &mut MaybeUninit<crate::params::Input<'_>>,
    ),
    blur: &'a Blur,
    #[cfg(feature = "comparison")]
    encode: unsafe extern "C" fn(Frame, &Plan, &Raster, &Bound, &Bindings) -> bool,
    #[cfg(feature = "comparison")]
    destroy: unsafe extern "C" fn(Frame),
    #[cfg(not(feature = "comparison"))]
    coverage: unsafe extern "C" fn(Draw) -> crate::geometry_ffi::CoverageInputs,
    #[cfg(feature = "comparison")]
    trace: unsafe extern "C" fn(Frame, Rect, Crop, bool),
    #[cfg(not(feature = "comparison"))]
    trace: unsafe extern "C" fn(Frame, Rect, Crop, bool, i32),
}

// Only a nonempty emission can be tiled or encoded. Keep raw addresses,
// never references to the stream allocations across a producer wait.
#[cfg(not(feature = "comparison"))]
struct Emitted {
    vertices: *const crate::geometry_ffi::Vertex,
    params: *mut Params,
    coverage: crate::geometry_ffi::CoverageInputs,
}

// Created only by the locked entry point below. Callbacks receive the same
// validated draw and frame, with no borrow of mutable job state outstanding.
struct Encoder<'a> {
    ops: &'a Commands<'a>,
    frame: Frame,
    draw: Draw,
    stages: &'a Stages,
    #[cfg(not(feature = "comparison"))]
    target: &'a Target,
    #[cfg(not(feature = "comparison"))]
    fields: super::inputs::Inputs,
    #[cfg(not(feature = "comparison"))]
    emitted: Option<Emitted>,
    #[cfg(not(feature = "comparison"))]
    uif: *mut crate::v3d::Surface,
}

impl Renderer for Encoder<'_> {
    fn switch(&mut self, track: bool, blur: bool) -> [SurfaceRef; 2] {
        let mut reads = [SurfaceRef {
            handle: 0,
            surface_id: 0,
        }; 2];
        #[cfg(feature = "comparison")]
        // SAFETY: The fixture lends a live frame with two read slots.
        unsafe {
            (self.ops.switch)(self.frame, track, blur, &mut reads)
        };
        #[cfg(not(feature = "comparison"))]
        {
            let area = if track {
                // SAFETY: Only image and blur stages use the first UV set.
                unsafe { self.fields.area(blur) }
            } else {
                None
            };
            let prefix = &mut reads[..self.stages.count as usize];
            // SAFETY: Stages resolves at most two slots. Their identities
            // remain live and independent of the jobs through the switch.
            unsafe {
                self.fields.references(prefix);
                self.ops
                    .textures
                    .order
                    .switch_target(self.target, self.fields.dst, prefix, area);
            }
        }
        reads
    }

    fn raster(&self, limit: u32) -> Raster {
        #[cfg(feature = "comparison")]
        // SAFETY: The draw supplies its active raster fields for this call.
        unsafe {
            (self.ops.raster)(self.draw, limit)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: Normalization and validation established which fields
        // are active, including whether custom blend bytes may be read.
        unsafe { (self.ops.raster)(self.draw) }.raster(limit)
    }

    #[cfg(feature = "comparison")]
    fn settings(&self, raster: &Raster) -> Pipeline {
        // SAFETY: Both blend modes come from this draw's accepted raster.
        unsafe {
            (self.ops.settings)(
                self.draw,
                self.stages,
                raster.hardware_blend,
                raster.shader_blend,
            )
        }
    }

    #[cfg(not(feature = "comparison"))]
    fn settings(&self, raster: &Raster) -> Pipeline {
        // SAFETY: The raster and normalized stages belong to this draw.
        // The diagnostic switch cache is available under the lock.
        unsafe {
            self.fields
                .settings(self.stages, raster, &self.ops.textures.order.driver())
        }
    }

    #[cfg(feature = "comparison")]
    fn crop(&self, crop: &mut Crop) -> bool {
        // SAFETY: Only a normalized blur supplies offsets and a footprint.
        unsafe { (self.ops.crop)(self.draw, crop) }
    }

    #[cfg(not(feature = "comparison"))]
    fn crop(&self, crop: &mut Crop) -> bool {
        // SAFETY: Only a validated blur draw reaches this projection.
        let source = unsafe { (self.ops.blur_source)(self.draw) };
        // SAFETY: No state borrow survives while reading the locked switch cache.
        let jobs = unsafe { self.ops.textures.order.driver() };
        if !source.eligible(|| jobs.off(c"blurtmu")) {
            return false;
        }
        // SAFETY: The eligible source and its geometry stay live through measurement.
        unsafe { self.fields.crop(crop) }
    }

    #[cfg(feature = "comparison")]
    fn keys(&mut self) -> (u64, u32, bool) {
        let mut blocks = 0;
        let mut unbounded = false;
        // SAFETY: The callback projects active color programs under g_lock.
        let key = unsafe { (self.ops.keys)(self.frame, &mut blocks, &mut unbounded) };
        (key, blocks, unbounded)
    }

    #[cfg(not(feature = "comparison"))]
    fn keys(&mut self) -> (u64, u32, bool) {
        // SAFETY: The validated target and switch cache stay live under g_lock.
        let jobs = unsafe { self.ops.textures.order.driver() };
        // SAFETY: The native client retains the target's active flags.
        let unbounded = unsafe { self.fields.unbounded() };
        // SAFETY: Normalized stages select only active slots. The projection
        // reads no program table entries while assigning IDs for this draw.
        let (key, blocks) = unsafe {
            self.ops.pipelines.keys(self.stages, |slot, format| {
                self.fields.texture(slot, format, &jobs)
            })
        };
        (key, blocks, unbounded)
    }

    fn pipeline(&mut self, key: u64) -> Handle {
        #[cfg(feature = "comparison")]
        // SAFETY: The native cache retains a compiled pipeline for the draw.
        unsafe {
            (self.ops.pipeline)(key)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The program assignment finished before this locked lookup.
        unsafe {
            self.ops.pipelines.lookup(key)
        }
    }

    fn action(&self, plan: &Plan, inputs: &Inputs, room: Room, readers: &Pending) -> Action {
        // SAFETY: No operation has changed the job since the locked snapshot.
        unsafe {
            self.ops
                .job
                .check(room, |room, bos| plan.action(inputs, room, readers, bos))
        }
    }

    fn streams(&self) -> StreamBuffers {
        // SAFETY: Successful binding leaves the current slot active.
        unsafe { (self.ops.job.streams)() }
    }

    #[cfg(feature = "comparison")]
    fn emit(
        &mut self,
        raster: &Raster,
        bound: &Bound,
        streams: &Selected,
        bytes: u32,
        key: u64,
        clip: &mut Rect,
    ) -> u32 {
        // SAFETY: The admitted streams cover this vertex and parameter
        // reservation. Native code retains all possibly unwritten bytes.
        unsafe { (self.ops.emit)(self.frame, raster, bound, streams, bytes, key, clip) }
    }

    #[cfg(not(feature = "comparison"))]
    fn emit(
        &mut self,
        raster: &Raster,
        bound: &Bound,
        streams: &Selected,
        bytes: u32,
        key: u64,
        clip: &mut Rect,
    ) -> u32 {
        // SAFETY: Binding selected the active job under g_lock. Copy its
        // offset before borrowing either mapped range or calling native code.
        let mut jobs = unsafe { self.ops.textures.order.driver() };
        let (offset, _) = jobs.state().open.progress.stream_bytes();
        // SAFETY: Admission reserved space for every candidate triangle.
        let vertices = unsafe { crate::storage_ffi::mapped(streams.vertex, offset).cast() };
        // SAFETY: The draw and scratch addresses stay live through encoding.
        // No rectangle storage is touched until the job accepts this draw.
        let coverage = unsafe { (self.ops.coverage)(self.draw) };
        // SAFETY: Client vertices and the writable output are disjoint.
        let count = unsafe { coverage.emit(&self.fields, self.target, vertices, clip) };
        if count == 0 {
            return 0;
        }
        // SAFETY: The parameter reservation is disjoint from the emitted
        // vertices even when both ranges use the compact BO.
        let params =
            unsafe { crate::storage_ffi::mapped(streams.params, streams.param_offset).cast() };
        let mut input = MaybeUninit::uninit();
        // SAFETY: params.h initializes the whole descriptor. Its array
        // pointers borrow the live draw as possibly unwritten words. The
        // plan reserved one extra stride for each selected color program.
        unsafe {
            (self.ops.parameters)(self.frame, raster, bound, key, &mut input);
            crate::params_ffi::write(params, bytes, input.assume_init_ref());
        }
        self.emitted = Some(Emitted {
            vertices,
            params,
            coverage,
        });
        count
    }

    fn capacity(&self) -> u32 {
        // SAFETY: The active slot owns its optional BO. Read only the size
        // and keep no reference to the slot or the buffer across a wait.
        unsafe { (*(self.ops.blur.slot)()).map_or(0, |bo| (*bo.as_ptr()).size) }
    }

    fn wait(&mut self, slot: i32) {
        // SAFETY: The pending producer has a valid slot. No queue borrow is live.
        unsafe { self.ops.textures.wait_slot(slot) }
    }

    fn blur(&mut self, bound: &Bound, crop: Crop, copy: BlurCopy) -> Result<Handle, Failure> {
        let ops = self.ops.blur;
        #[cfg(feature = "comparison")]
        let mut params = null_mut();
        #[cfg(not(feature = "comparison"))]
        let params = self.emitted.as_ref().expect("nonempty blur draw").params;
        // SAFETY: Reacquire the current slot after all waits. The callbacks
        // use only the supplied BO, device and frame, never the slot itself.
        let slot = unsafe { &mut *(ops.slot)() };
        let surface = render::copy_blur(
            slot,
            copy.allocate,
            // SAFETY: The prior user of this slot retired before job begin.
            |old| unsafe { ops.release(old) },
            // SAFETY: The active slot retains its private BO through retirement.
            || unsafe { ops.allocate(crop.bytes) },
            |bo| {
                #[cfg(feature = "comparison")]
                // SAFETY: The fixture lends the surface and parameter block.
                // Only a successfully prepared command reaches submission.
                unsafe {
                    let surface =
                        (ops.prepare)(self.frame, bound, crop, copy.offset, bo, &mut params)?;
                    (ops.submit)(self.frame).then_some(surface)
                }
                #[cfg(not(feature = "comparison"))]
                {
                    let raster = bound.blur_raster(crop, copy.offset)?;
                    // SAFETY: The validated source has retired all producers.
                    // The slot owns an exclusive, sufficiently large destination.
                    let surface =
                        unsafe { crate::v3d::copy_blur(ops.device, &raster, bo.as_ptr().cast()) }?;
                    // SAFETY: record lends this distinct local through encoding.
                    unsafe { self.uif.write(surface) };
                    NonNull::new(self.uif.cast())
                }
            },
        )?;
        // SAFETY: The base block written by emit is still exclusively held.
        // Publish the crop only after a successful transfer and before hashing.
        unsafe { (*params).crop(crop.x, crop.y, crop.width, crop.height) };
        Ok(surface)
    }

    #[cfg(feature = "comparison")]
    fn encode(&mut self, plan: &Plan, raster: &Raster, bound: &Bound, bindings: &Bindings) -> bool {
        // SAFETY: The current job owns the admitted streams. The encoder
        // hashes native bytes and consumes the bindings before returning.
        unsafe { (self.ops.encode)(self.frame, plan, raster, bound, bindings) }
    }

    #[cfg(not(feature = "comparison"))]
    fn encode(&mut self, plan: &Plan, raster: &Raster, bound: &Bound, bindings: &Bindings) -> bool {
        let order = self.ops.textures.order;
        let emitted = self.emitted.take().expect("nonempty draw");
        let hash = |record: &crate::draw_plan::Record| {
            // SAFETY: The recording stays in its slot under g_lock. Copy
            // the hash before projecting any mapped client data.
            let mut jobs = unsafe { order.driver() };
            let initial = jobs.state().open.hash;
            if initial != 0 {
                // SAFETY: The active slot and bound textures own the emitted
                // ranges. The byte mixer accepts uninitialized row padding.
                let hash = unsafe {
                    let pixels = crate::draw_plan_ffi::NativePixels::emitted(
                        emitted.vertices,
                        emitted.params,
                        bindings,
                        bound.samples,
                        self.stages.count as usize,
                    );
                    let mix = (*order.finish).mix;
                    crate::draw_plan_ffi::hash_draw(initial, plan, record, raster, &pixels, mix)
                };
                jobs.state().open.hash = hash;
            }
        };
        // SAFETY: The current slot owns the admitted streams. Hashing
        // finishes before the encoder borrows the job or reports a failure.
        if !unsafe { self.ops.job.encode(order, bindings, Some(raster), hash) } {
            return false;
        }
        // SAFETY: Only a successful draw can update coverage. The client
        // vertices and locked scratch rectangles stay live through the call.
        unsafe {
            emitted.coverage.record(
                self.ops.job.job,
                raster.triangles,
                plan.opaque,
                bindings.clip,
            );
        }
        true
    }

    fn destroy(&mut self) {
        #[cfg(feature = "comparison")]
        // SAFETY: The script owns this failed recording until destruction.
        unsafe {
            (self.ops.destroy)(self.frame)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: Only a failed, inactive recording is destroyed. No borrows
        // of this job or its streams remain.
        unsafe {
            crate::v3d::destroy_job(self.ops.job.job)
        }
    }

    fn trace(&self, clip: Rect, crop: Crop, tiled: bool) {
        #[cfg(feature = "comparison")]
        // SAFETY: The first recorded blur supplies initialized tap metadata.
        unsafe {
            (self.ops.trace)(self.frame, clip, crop, tiled)
        }
        #[cfg(not(feature = "comparison"))]
        // SAFETY: This blur has a validated tap prefix. The native formatter
        // retains no pointer to the client draw or the crop.
        unsafe {
            let reach = self.fields.blur_reach();
            (self.ops.trace)(self.frame, clip, crop, tiled, reach)
        }
    }
}

/// # Safety
/// Hold g_lock. Supply render.h operations, a live native frame containing
/// this validated draw, its normalized stages and the same target key. Keep
/// the disjoint client data, callbacks and order.h storage live throughout.
pub(super) unsafe fn record(
    ops: &Commands<'_>,
    frame: Frame,
    draw: Draw,
    stages: &Stages,
    target: Target,
) -> Result<bool, Failure> {
    // SAFETY: The caller grants order.h access between native operations.
    let mut jobs = unsafe { ops.textures.order.driver() };
    let mut textures = SourceDraw {
        ops: ops.textures,
        draw,
        #[cfg(not(feature = "comparison"))]
        target: &target,
    };
    #[cfg(not(feature = "comparison"))]
    let mut uif = MaybeUninit::uninit();
    let mut renderer = Encoder {
        ops,
        frame,
        draw,
        stages,
        #[cfg(not(feature = "comparison"))]
        target: &target,
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The draw lends addresses without accessing inactive
        // texture or vertex data. The frame retains them through recording.
        fields: unsafe { (ops.fields)(draw) },
        #[cfg(not(feature = "comparison"))]
        emitted: None,
        #[cfg(not(feature = "comparison"))]
        uif: uif.as_mut_ptr(),
    };
    render::record(&mut jobs, &mut textures, &mut renderer, stages, &target)
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply the locked draw, stages, frame and operations required by record.
// SAFETY: Unique definition matching render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_draw(
    ops: &Commands<'_>,
    frame: Frame,
    draw: Draw,
    stages: &Stages,
    target: Target,
) -> super::Status {
    // SAFETY: The fixture lends the frame and validated draw for this call.
    unsafe { record(ops, frame, draw, stages, target) }.into()
}

#[cfg(not(feature = "comparison"))]
#[repr(C)]
struct ClearOps<'a> {
    draw: &'a super::DrawOps<'a>,
    fields: unsafe extern "C" fn(*const Source) -> Surface,
    target: unsafe extern "C" fn(*const Source) -> Target,
    replace: unsafe extern "C" fn(&Color),
    prepare: unsafe extern "C" fn(*mut c_void, *const Source, &Quad),
}

#[cfg(not(feature = "comparison"))]
const _: () = {
    use core::mem::offset_of;
    type Ops = ClearOps<'static>;
    assert!(size_of::<Ops>() == 40 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, draw) == 0 && offset_of!(Ops, fields) == 8);
    assert!(offset_of!(Ops, target) == 16 && offset_of!(Ops, replace) == 24);
    assert!(offset_of!(Ops, prepare) == 32);
};

#[cfg(not(feature = "comparison"))]
/// # Safety
/// Enter unlocked. Non-null inputs lend the surface's active fields and
/// four color components on a nonempty surface. The frame points to the
/// exclusive uninitialized draw. The prepare callback fills it for the
/// synchronous draw only, retaining no vertices afterwards.
// SAFETY: Sole definition of the production clear entry in render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_submit_clear(
    ops: &ClearOps<'_>,
    conn: u32,
    dst: *const Source,
    rgba: *const [f32; 4],
    draw: *mut c_void,
    frame: Frame,
) -> bool {
    // SAFETY: The availability check precedes every client read, even for
    // rejected clears. Only inspect the height after a nonzero width.
    if !unsafe { ops.draw.session.enabled() } || dst.is_null() || rgba.is_null() {
        return false;
    }
    // SAFETY: The non-null surface lends these fields of its checked prefix.
    if unsafe { (*dst).width == 0 || (*dst).height == 0 } {
        return false;
    }
    // SAFETY: The client lends all four components on a nonempty surface.
    let input = Color(unsafe { rgba.read() });
    // SAFETY: The projection reads storage and VA only for a nonzero handle.
    let surface = unsafe { (ops.fields)(dst) };
    render::clear(
        surface,
        input,
        // SAFETY: The lock protects device setup and both job slots. Only a
        // validated hardware clear may request the full native target key.
        |color| unsafe {
            ops.draw.session.locked(|| {
                if !ops.draw.setup.initialize(conn) {
                    return false;
                }
                pectin_hardware_clear(
                    ops.draw.render.textures.order,
                    (ops.target)(dst),
                    (*dst).reference,
                    dst.cast(),
                    color,
                    ops.replace,
                )
            })
        },
        // SAFETY: The hardware attempt released g_lock. Both the six vertices
        // and the initialized frame stay live through the ordinary draw, which
        // must probe availability again before reacquiring the mutex.
        |quad| unsafe {
            (ops.prepare)(draw, dst, quad);
            super::pectin_submit_draw(ops.draw, conn, draw, frame, core::ptr::null_mut()) != 0
        },
    )
}

#[cfg(feature = "comparison")]
/// # Safety
/// Supply a live destination and its active fields. Both callbacks must be
/// synchronous, unwind-free and retain no temporary color or vertex pointer.
/// The hardware attempt releases the compositor lock before returning.
// SAFETY: Unique definition matching render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_clear_surface(
    conn: u32,
    dst: Draw,
    surface: Surface,
    input: Color,
    hardware: unsafe extern "C" fn(u32, Draw, &Color) -> bool,
    draw: unsafe extern "C" fn(u32, Draw, &Quad) -> bool,
) -> bool {
    render::clear(
        surface,
        input,
        // SAFETY: This callback receives the live target and a clamped color.
        |color| unsafe { hardware(conn, dst, color) },
        // SAFETY: The six vertices stay live through the synchronous call.
        |quad| unsafe { draw(conn, dst, quad) },
    )
}

/// # Safety
/// Hold g_lock with a validated destination and color, with synchronous
/// callbacks as specified in render.h. The fixture switches before entry.
// SAFETY: Only the comparison calls this operation by its render.h name.
#[cfg_attr(feature = "comparison", unsafe(no_mangle))]
unsafe extern "C" fn pectin_hardware_clear(
    order: &Native,
    target: Target,
    #[cfg(not(feature = "comparison"))] reference: SurfaceRef,
    dst: Draw,
    color: &Color,
    replace: unsafe extern "C" fn(&Color),
    #[cfg(feature = "comparison")] begin: unsafe extern "C" fn(Draw, &Color) -> bool,
) -> bool {
    #[cfg(not(feature = "comparison"))]
    // SAFETY: A clear targets the validated surface and reads no textures.
    unsafe {
        order.switch_target(&target, reference, &[], None)
    }
    // SAFETY: The caller grants order.h access between native operations.
    let mut jobs = unsafe { order.driver() };
    render::hardware_clear(
        &mut jobs,
        target,
        // SAFETY: The selected pass is an active, replaceable clear.
        || unsafe { replace(color) },
        #[cfg(feature = "comparison")]
        // SAFETY: The scripted begin borrows both inputs synchronously.
        || unsafe { begin(dst, color) },
        #[cfg(not(feature = "comparison"))]
        // SAFETY: The validated target stays live and no state borrow remains.
        || unsafe { order.begin(dst, Some(color.0)) },
    )
}

const _: () = {
    use core::mem::offset_of;
    type Ops = Commands<'static>;
    assert!(align_of::<Blur>() == 8);
    assert!(offset_of!(Blur, device) == 0 && offset_of!(Blur, slot) == 8);
    assert!(align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, textures) == 0);
    assert!(offset_of!(Ops, raster) == 16);
    #[cfg(feature = "comparison")]
    {
        assert!(offset_of!(Ops, switch) == 8 && offset_of!(Ops, settings) == 24);
        assert!(offset_of!(Ops, crop) == 32 && offset_of!(Ops, keys) == 40);
        assert!(offset_of!(Ops, pipeline) == 48 && offset_of!(Ops, job) == 56);
        assert!(offset_of!(Ops, emit) == 64 && offset_of!(Ops, blur) == 72);
        assert!(offset_of!(Ops, trace) == 96 && size_of::<Ops>() == 104);
        assert!(size_of::<Blur>() == 48);
        assert!(offset_of!(Blur, create) == 16 && offset_of!(Blur, destroy) == 24);
        assert!(offset_of!(Blur, prepare) == 32 && offset_of!(Blur, submit) == 40);
        assert!(offset_of!(Ops, encode) == 80 && offset_of!(Ops, destroy) == 88);
    }
    #[cfg(not(feature = "comparison"))]
    {
        assert!(offset_of!(Ops, fields) == 8 && offset_of!(Ops, blur_source) == 24);
        assert!(offset_of!(Ops, pipelines) == 32 && offset_of!(Ops, job) == 40);
        assert!(offset_of!(Ops, parameters) == 48 && offset_of!(Ops, blur) == 56);
        assert!(offset_of!(Ops, coverage) == 64 && offset_of!(Ops, trace) == 72);
        assert!(size_of::<Ops>() == 80);
        assert!(size_of::<Blur>() == 16);
    }
};
