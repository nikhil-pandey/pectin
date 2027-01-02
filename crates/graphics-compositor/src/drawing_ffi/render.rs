//! render.h operations. A native frame keeps the client draw live. The
//! encoder holds the mapped stream addresses and optional tiled surface.

use super::descriptor::{ClientDraw, Source};
use super::{Draw, Operations, SourceDraw};
use crate::batch::SurfaceRef;
use crate::display::Target;
use crate::draw_plan::{Action, Bindings, Inputs, Plan, Room};
use crate::draw_plan_ffi::DrawJob;
use crate::drawing::render::{self, Renderer};
use crate::drawing::{BlurCopy, Bound, Failure, Stages};
use crate::geometry::{Crop, Rect};
use crate::order::Jobs;
use crate::params::Params;
use crate::pipeline::Pipeline;
use crate::schedule::Pending;
use crate::stage::Raster;
use crate::storage::{Buffer, Handle, Selected, StreamBuffers};
use crate::validation::presentation::Color;
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr::NonNull;
impl Bound {
    fn blur_raster(&self, crop: crate::geometry::Crop, offset: u32) -> Option<crate::v3d::Surface> {
        Some(crate::v3d::raster(
            self.buffers[0]?.as_ptr(),
            offset,
            crop.width,
            crop.height,
            self.pitch[0],
            crate::v3d::RGBA16F,
        ))
    }
}

type Device = *mut c_void;

#[repr(C)]
struct Blur {
    device: Device,
    streams: *const crate::storage_ffi::StreamStorage,
}

impl Blur {
    /// # Safety
    /// Hold g_lock with the active slot available for a fresh query.
    /// Use its BO field only until the next wait or queue operation.
    unsafe fn slot(&self) -> *mut Option<NonNull<Buffer>> {
        // SAFETY: The current index selects a live submission slot. Do not
        // borrow its pool or the separate vertex and parameter buffers.
        unsafe { &raw mut (*(*self.streams).current()).blur }
    }

    /// # Safety
    /// Hold the device live and retain the new allocation until the last
    /// GPU use. Only the GPU writes this UIF buffer, so it needs no pre-sync.
    unsafe fn allocate(&self, bytes: u32) -> Option<NonNull<Buffer>> {
        // SAFETY: The device returns an exclusively owned BO.
        unsafe {
            super::blur::allocate(bytes, |bytes, name, map| {
                NonNull::new(crate::v3d::create_buffer(self.device, bytes, name, map).cast())
            })
        }
    }

    /// # Safety
    /// Return the slot's exclusive BO after its previous user retired.
    unsafe fn release(&self, bo: NonNull<Buffer>) {
        // SAFETY: The slot relinquishes its allocation on the same device.
        unsafe { crate::v3d::destroy_buffer(self.device, bo.as_ptr().cast()) }
    }
}

#[repr(C)]
pub(super) struct Commands<'a> {
    pub(super) textures: &'a Operations<'a>,
    pipelines: &'a crate::pipeline_ffi::Pipelines,
    job: &'a DrawJob,
    blur: &'a Blur,
    touch: *mut [Rect; crate::geometry::MAX_TRIANGLES],
    full: *mut [Rect; crate::geometry::MAX_TRIANGLES / 2],
}

// Only a nonempty emission can be tiled or encoded. Keep raw addresses,
// never references to the stream allocations across a producer wait.
struct Emitted {
    vertices: *const crate::geometry::Vertex,
    params: *mut Params,
    coverage: crate::geometry_ffi::CoverageInputs,
}

// Created only by the locked entry point below. Callbacks receive the same
// validated draw and frame, with no borrow of mutable job state outstanding.
struct Encoder<'a> {
    ops: &'a Commands<'a>,
    draw: Draw,
    stages: &'a Stages,
    target: &'a Target,
    fields: super::inputs::Inputs,
    emitted: Option<Emitted>,
    uif: *mut crate::v3d::Surface,
}

impl Renderer for Encoder<'_> {
    fn switch(&mut self, track: bool, blur: bool) -> [SurfaceRef; 2] {
        let mut reads = [SurfaceRef {
            handle: 0,
            surface_id: 0,
        }; 2];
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
        // SAFETY: Normalization and validation established which fields
        // are active, including whether custom blend bytes may be read.
        unsafe { ClientDraw::raster(self.draw) }.raster(limit)
    }

    fn settings(&self, raster: &Raster) -> Pipeline {
        // SAFETY: The raster and normalized stages belong to this draw.
        // The diagnostic switch cache is available under the lock.
        unsafe {
            let jobs = self.ops.textures.order.driver();
            self.fields
                .settings(self.stages, raster, |name| jobs.off(name))
        }
    }

    fn crop(&self, crop: &mut Crop) -> bool {
        // SAFETY: Only a validated blur draw reaches this projection.
        let source = unsafe { ClientDraw::blur_source(self.draw) };
        // SAFETY: No state borrow survives while reading the locked switch cache.
        let jobs = unsafe { self.ops.textures.order.driver() };
        if !source.eligible(|name| jobs.off(name)) {
            return false;
        }
        // SAFETY: The eligible source and its geometry stay live through measurement.
        unsafe {
            self.fields
                .crop(crop, crate::geometry_ffi::Transform::Metal)
        }
    }

    fn keys(&mut self) -> (u64, u32, bool) {
        // SAFETY: The validated target and switch cache stay live under g_lock.
        let jobs = unsafe { self.ops.textures.order.driver() };
        // SAFETY: The native client retains the target's active flags.
        let unbounded = unsafe { self.fields.unbounded() };
        // SAFETY: Normalized stages select only active slots. The projection
        // reads no program table entries while assigning IDs for this draw.
        let (key, blocks) = unsafe {
            self.ops.pipelines.keys(self.stages, |slot, format| {
                self.fields.texture(slot, format, |name| jobs.off(name))
            })
        };
        (key, blocks, unbounded)
    }

    fn pipeline(&mut self, key: u64) -> Handle {
        // SAFETY: The program assignment finished before this locked lookup.
        unsafe { self.ops.pipelines.lookup(key) }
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
        unsafe { self.ops.job.streams() }
    }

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
        let coverage = unsafe { ClientDraw::coverage(self.draw, self.ops.touch, self.ops.full) };
        // SAFETY: Client vertices and the writable output are disjoint.
        let count = unsafe {
            coverage.emit(
                &self.fields,
                self.target,
                crate::geometry_ffi::Transform::Metal,
                vertices,
                clip,
            )
        };
        if count == 0 {
            return 0;
        }
        // SAFETY: The parameter reservation is disjoint from the emitted
        // vertices even when both ranges use the compact BO.
        let params =
            unsafe { crate::storage_ffi::mapped(streams.params, streams.param_offset).cast() };
        // SAFETY: The nonempty draw supplies the active scalar inputs and
        // lends opaque arrays until write has copied the reserved blocks.
        unsafe {
            let input = ClientDraw::parameters(
                self.draw,
                self.stages,
                raster,
                bound.pitch,
                bound.alpha_offset,
                bound.alpha_pitch,
                key,
            );
            crate::params_ffi::write(params, bytes, &input);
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
        unsafe { (*self.ops.blur.slot()).map_or(0, |bo| (*bo.as_ptr()).size) }
    }

    fn wait(&mut self, slot: i32) {
        // SAFETY: The pending producer has a valid slot. No queue borrow is live.
        unsafe { self.ops.textures.wait_slot(slot) }
    }

    fn blur(&mut self, bound: &Bound, crop: Crop, copy: BlurCopy) -> Result<Handle, Failure> {
        let ops = self.ops.blur;
        let params = self.emitted.as_ref().expect("nonempty blur draw").params;
        // SAFETY: Reacquire the current slot after all waits. The callbacks
        // use only the supplied BO, device and frame, never the slot itself.
        let slot = unsafe { &mut *ops.slot() };
        let surface = render::copy_blur(
            slot,
            copy.allocate,
            // SAFETY: The prior user of this slot retired before job begin.
            |old| unsafe { ops.release(old) },
            // SAFETY: The active slot retains its private BO through retirement.
            || unsafe { ops.allocate(crop.bytes) },
            |bo| {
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
                self.ops.job.active.job,
                raster.triangles,
                plan.opaque,
                bindings.clip,
            );
        }
        true
    }

    fn destroy(&mut self) {
        // SAFETY: Only a failed, inactive recording is destroyed. No borrows
        // of this job or its streams remain.
        unsafe { crate::v3d::destroy_job(self.ops.job.active.job) }
    }

    fn trace(&self, clip: Rect, crop: Crop, tiled: bool) {
        let draw = self.draw.cast::<ClientDraw>();
        let layout = if tiled { 'T' } else { 'R' };
        // SAFETY: The first recorded blur has a validated tap prefix and
        // initialized first-texture metadata. Only this encoder can update
        // the locked open batch's trace. Leave bytes after the NUL untouched.
        unsafe {
            let reach = self.fields.blur_reach();
            let src = self.fields.textures[0];
            let line = crate::runtime::report::Report::<80>::new(format_args!(
                "/b{}x{}:{}x{}:{}x{}:{reach}/{layout}{}x{}-g{}-l{}-f{}",
                (*draw).blur_taps,
                (*draw).blur_sym,
                (*src).width,
                (*src).height,
                clip.x1.wrapping_sub(clip.x0),
                clip.y1.wrapping_sub(clip.y0),
                crop.width,
                crop.height,
                (*src).clean,
                (*src).linear as u32,
                (*src).fmt as u32
            ));
            let text = line.text().to_bytes_with_nul();
            let out = &raw mut (*self.ops.textures.order.open).blur;
            text.as_ptr().copy_to_nonoverlapping(out.cast(), text.len());
        }
    }
}

/// # Safety
/// Hold g_lock. Supply render.h operations, a validated client draw, its
/// normalized stages and the same target key. Keep the disjoint client
/// data, callbacks and order.h storage live throughout.
pub(super) unsafe fn record(
    ops: &Commands<'_>,
    draw: Draw,
    stages: &Stages,
    target: Target,
) -> Result<bool, Failure> {
    // SAFETY: The caller grants order.h access between native operations.
    let mut jobs = unsafe { ops.textures.order.driver() };
    let mut textures = SourceDraw {
        ops: ops.textures,
        draw,
        target: &target,
    };
    let mut uif = MaybeUninit::uninit();
    let mut renderer = Encoder {
        ops,
        draw,
        stages,
        target: &target,
        // SAFETY: The draw lends addresses without accessing inactive
        // texture or vertex data. The frame retains them through recording.
        fields: unsafe { super::inputs::Inputs::project(draw) },
        emitted: None,
        uif: uif.as_mut_ptr(),
    };
    render::record(&mut jobs, &mut textures, &mut renderer, stages, &target)
}

/// # Safety
/// Enter unlocked. Non-null inputs lend the surface's active fields and
/// four color components on a nonempty surface. Keep client BOs live
/// through GPU completion.
pub(crate) unsafe fn submit_clear(
    ops: &super::DrawOps<'_>,
    conn: u32,
    dst: *const Source,
    rgba: *const [f32; 4],
) -> bool {
    // SAFETY: The availability check precedes every client read, even for
    // rejected clears. Only inspect the height after a nonzero width.
    if !unsafe { ops.session.enabled() } || dst.is_null() || rgba.is_null() {
        return false;
    }
    // SAFETY: The non-null surface lends these descriptor fields.
    if unsafe { (*dst).width == 0 || (*dst).height == 0 } {
        return false;
    }
    // SAFETY: The client lends all four components on a nonempty surface.
    let input = Color(unsafe { rgba.read() });
    // SAFETY: The projection reads storage and VA only for a nonzero handle.
    let surface = unsafe { Source::clear_fields(dst) };
    render::clear(
        surface,
        input,
        // SAFETY: The lock protects device setup and both job slots. Only a
        // validated hardware clear may request the full target key.
        |color| unsafe {
            ops.session.locked(|| {
                if !ops.setup.initialize(conn) {
                    return false;
                }
                let order = ops.render.textures.order;
                let target = Source::target(dst);
                order.switch_target(&target, (*dst).reference, &[], None);
                let mut jobs = order.driver();
                render::hardware_clear(
                    &mut jobs,
                    target,
                    || crate::v3d::replace_clear(ops.render.job.active.job, color.0),
                    || order.begin(dst.cast(), Some(color.0)),
                )
            })
        },
        // SAFETY: The hardware attempt released g_lock. The six vertices
        // stay live through the draw, which probes availability again.
        |quad| unsafe { ClientDraw::clear(ops, conn, dst, quad) },
    )
}

const _: () = {
    use core::mem::offset_of;
    type Ops = Commands<'static>;
    assert!(align_of::<Blur>() == 8);
    assert!(offset_of!(Blur, device) == 0);
    assert!(offset_of!(Blur, streams) == 8);
    assert!(align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, textures) == 0);
    assert!(offset_of!(Ops, pipelines) == 8 && offset_of!(Ops, job) == 16);
    assert!(offset_of!(Ops, blur) == 24 && offset_of!(Ops, touch) == 32);
    assert!(offset_of!(Ops, full) == 40 && size_of::<Ops>() == 48);
    assert!(size_of::<Blur>() == 16);
};
