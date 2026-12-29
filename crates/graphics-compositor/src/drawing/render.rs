//! Record a validated WindowServer draw. Mapped writes, native surface
//! projection and the V3D encoder stay on the other side of this interface.
#![forbid(unsafe_code)]

use super::{BlurCopy, Bound, Failure, Prepared, Stages, Textures};
use crate::batch::SurfaceRef;
use crate::display::Target;
use crate::draw_plan::{Action, Bindings, Inputs, Plan, Room, VERTEX_BYTES};
use crate::geometry::{Crop, Rect};
use crate::order::{self, Jobs};
use crate::pipeline::Pipeline;
use crate::rings::{Usage, VERTEX_CAPACITY};
use crate::runtime;
use crate::schedule::Pending;
use crate::stage::{self, Raster};
use crate::storage::{Buffer, Handle, Selected, StreamBuffers};
use crate::validation::Surface;
use crate::validation::presentation::{self, Color, Quad};
use core::ptr::NonNull;

pub trait Renderer {
    fn switch(&mut self, track: bool, blur: bool) -> [SurfaceRef; 2];
    fn raster(&self, limit: u32) -> Raster;
    fn settings(&self, raster: &Raster) -> Pipeline;
    fn crop(&self, crop: &mut Crop) -> bool;
    fn keys(&mut self) -> (u64, u32, bool);
    fn pipeline(&mut self, key: u64) -> Handle;
    fn action(&self, plan: &Plan, inputs: &Inputs, room: Room, readers: &Pending) -> Action;
    fn streams(&self) -> StreamBuffers;
    fn emit(
        &mut self,
        raster: &Raster,
        bound: &Bound,
        streams: &Selected,
        bytes: u32,
        key: u64,
        clip: &mut Rect,
    ) -> u32;
    fn capacity(&self) -> u32;
    fn wait(&mut self, slot: i32);
    fn blur(&mut self, bound: &Bound, crop: Crop, copy: BlurCopy) -> Result<Handle, Failure>;
    fn encode(&mut self, plan: &Plan, raster: &Raster, bound: &Bound, bindings: &Bindings) -> bool;
    fn destroy(&mut self);
    fn trace(&self, clip: Rect, crop: Crop, tiled: bool);
}

// The wait has retired every producer. Replacing the slot destroys its old
// buffer even when allocation fails. A failed TFU leaves a new buffer in the
// slot for reuse, but must not publish a tiled binding or change the crop.
pub(crate) fn copy_blur(
    slot: &mut Option<NonNull<Buffer>>,
    allocate: bool,
    destroy: impl FnOnce(NonNull<Buffer>),
    create: impl FnOnce() -> Option<NonNull<Buffer>>,
    prepare: impl FnOnce(NonNull<Buffer>) -> Handle,
    submit: impl FnOnce() -> bool,
) -> Result<Handle, Failure> {
    if allocate {
        if let Some(old) = *slot {
            destroy(old);
        }
        *slot = create();
    }
    let buffer = slot.ok_or(Failure::Declined(c"blur-uif-alloc"))?;
    let surface = prepare(buffer).ok_or(Failure::Declined(c"blur-uif-copy"))?;
    if !submit() {
        return Err(Failure::Declined(c"blur-uif-copy"));
    }
    Ok(Some(surface))
}

pub fn record(
    jobs: &mut impl Jobs,
    textures: &mut impl Textures,
    renderer: &mut impl Renderer,
    stages: &Stages,
    target: &Target,
) -> Result<bool, Failure> {
    let blur = stages.op == stage::BLUR;
    let reads = renderer.switch(stages.op == stage::IMG || blur, blur);
    if runtime::dead() {
        return Err(Failure::Stopped);
    }
    // Uploaded texture identities and ring reservations belong to the job
    // selected above. Validate them even when clipping will discard the draw.
    let mut prepared = Prepared::default();
    prepared
        .prepare(jobs, textures, stages, target.handle)
        .map_err(Failure::Declined)?;
    let raster = renderer.raster(VERTEX_CAPACITY / (3 * VERTEX_BYTES));
    if raster.status != stage::DRAW {
        return Ok(raster.status == stage::SKIP);
    }

    let settings = renderer.settings(&raster);
    let mut crop = Crop::default();
    let cropped = blur && renderer.crop(&mut crop);
    let open = jobs.state().open;
    let prior = if cropped && open.active && open.target == *target {
        open.progress.ops
    } else {
        0
    };
    let (keys, blocks, unbounded) = renderer.keys();
    let plan = Plan::new(&settings, &raster, keys, blocks, unbounded, cropped, prior);
    let pipeline = renderer
        .pipeline(plan.pipeline_key)
        .ok_or(Failure::Declined(c"pipe-compile"))?;
    let state = jobs.state();
    let readers = state.queue.cache_readers;
    let room = Room::snapshot(&state);
    let action = renderer.action(&plan, &prepared.inputs, room, &readers);
    let bound = prepared.bind(jobs, textures, stages, target.handle, &reads, action)?;

    // Binding can submit a batch and select a different slot. Take stream
    // addresses, offsets and the available blur storage from the new job.
    let open = jobs.state().open;
    let (vertex_offset, params) = open.progress.stream_bytes();
    let usage = Usage::new((vertex_offset, params), open.small, open.large);
    let streams = renderer
        .streams()
        .select(usage, plan.vertex_bytes, plan.param_bytes);
    let mut clip = raster.clip;
    let count = renderer.emit(&raster, &bound, &streams, plan.param_bytes, keys, &mut clip);
    if count == 0 {
        return Ok(true);
    }
    let tiled = if plan.tiled {
        let copy = bound.blur(jobs, crop, renderer.capacity(), |slot| renderer.wait(slot));
        if !copy.ready {
            return Err(Failure::Stopped);
        }
        renderer.blur(&bound, crop, copy)?
    } else {
        None
    };
    let bindings = Bindings {
        pipeline: Some(pipeline),
        vertex: streams.vertex,
        params: streams.params,
        textures: bound.buffers,
        tiled,
        vertex_offset,
        param_offset: streams.param_offset,
        texture_offsets: bound.offsets,
        count,
        width: target.width,
        height: target.height,
        clip,
    };
    if !renderer.encode(&plan, &raster, &bound, &bindings) {
        // Encoding failed after earlier draws were batched. None can be submitted.
        jobs.state().open.active = false;
        renderer.destroy();
        return Err(Failure::Stopped);
    }
    let first_blur = jobs
        .state()
        .open
        .progress
        .record(stages.op as u32, count, plan.param_bytes);
    if first_blur {
        renderer.trace(clip, crop, plan.tiled);
    }
    runtime::drawn(count, false);
    Ok(true)
}

// The hardware attempt acquires and releases g_lock. A failed attempt must
// leave it unlocked before the ordinary draw entry point acquires it again.
pub fn clear(
    surface: Surface,
    input: Color,
    hardware: impl FnOnce(&Color) -> bool,
    draw: impl FnOnce(&Quad) -> bool,
) -> bool {
    let plan = surface.clear(input);
    if plan.action == presentation::REJECT {
        return false;
    }
    if plan.action == presentation::HARDWARE && hardware(&plan.color) {
        return true;
    }
    draw(&presentation::quad(
        surface.width,
        surface.height,
        plan.color,
        false,
    ))
}

pub fn hardware_clear(
    jobs: &mut impl Jobs,
    target: Target,
    replace: impl FnOnce(),
    begin: impl FnOnce() -> bool,
) -> bool {
    match order::clear(jobs, &target) {
        order::Clear::Replace => replace(),
        order::Clear::Begin => {
            if !begin() {
                return false;
            }
        }
        order::Clear::Reject => return false,
    }
    runtime::drawn(0, true);
    true
}
