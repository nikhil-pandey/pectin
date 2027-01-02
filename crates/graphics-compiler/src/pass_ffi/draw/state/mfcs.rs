//! Build the same native draw records as the standalone Metal workload.
use super::{Draw, State};
use crate::pass::Texture;
use crate::pass_ffi::Buffer;
use core::ffi::{c_int, c_void};
use core::mem::offset_of;

type Ptr = *mut c_void;

// SAFETY: The synchronous native entry borrows both records and their
// live resource bindings. It writes only within the diagnostic capacity.
unsafe extern "C" {
    fn mfrp_draw(pass: Ptr, state: &State, draw: &Draw, error: *mut u8, capacity: usize) -> c_int;
}

pub(crate) struct DrawState {
    state: State,
    draw: Draw,
}

impl DrawState {
    pub(crate) fn capture() -> Self {
        // SAFETY: The native records contain numbers, nullable pointers and
        // optional storage. Zero disables the unbound slots and all flags.
        let (mut state, draw): (State, Draw) = unsafe { core::mem::zeroed() };
        state.depth_compare = 7;
        Self { state, draw }
    }

    pub(crate) fn new(pipeline: Ptr, width: u32, height: u32, primitive: u8, count: u32) -> Self {
        let mut result = Self::capture();
        result.state.pipeline = pipeline;
        result.state.viewport = [0., 0., width.into(), height.into(), 0., 1.];
        result.draw.primitive = primitive;
        result.draw.vertex_count = count;
        result.draw.instance_count = 1;
        result
    }

    /// # Safety
    /// Retain all selected bindings and the pipeline through this poll.
    pub(crate) unsafe fn ready(&self, error: &mut [u8; 512]) -> i32 {
        // SAFETY: Both the pipeline and draw state are borrowed for this
        // call, and any queued work receives a copy of the computed key.
        unsafe {
            crate::render_ffi::variants::capture_ready(
                self.state.pipeline.cast_mut(),
                core::ptr::from_ref(&self.state).cast(),
                error,
            )
        }
    }

    pub(crate) fn pipeline(&mut self, pipeline: Ptr) {
        self.state.pipeline = pipeline;
    }

    pub(crate) fn captured_viewport(&mut self, viewport: [f64; 6]) {
        self.state.viewport = viewport;
    }

    pub(crate) fn scissor(&mut self, bounds: [u32; 4]) {
        self.state.has_scissor = 1;
        self.state.scissor = bounds;
    }

    pub(crate) fn cull(&mut self, mode: u8, winding: u8) {
        self.state.cull_mode = mode;
        self.state.winding = winding;
    }

    pub(crate) fn command(
        &mut self,
        primitive: u8,
        first: u32,
        count: u32,
        instances: u32,
        index: Option<(bool, Buffer)>,
    ) {
        // SAFETY: A zeroed native draw selects no base offsets or index
        // buffer. Every command replaces all fields of the preceding one.
        let mut draw: Draw = unsafe { core::mem::zeroed() };
        draw.primitive = primitive;
        draw.vertex_start = first;
        draw.vertex_count = count;
        draw.instance_count = instances;
        if let Some((wide, buffer)) = index {
            draw.indexed = 1;
            draw.index_type = u8::from(wide);
            draw.index.write(buffer);
        }
        self.draw = draw;
    }

    pub(crate) fn viewport(&mut self, [x, y, width, height]: [u32; 4]) {
        self.state.viewport = [x.into(), y.into(), width.into(), height.into(), 0., 1.];
    }

    pub(crate) fn instances(&mut self, count: u32) {
        self.draw.instance_count = count;
    }

    pub(crate) fn vertices(&mut self, start: u32, count: u32) {
        self.draw.vertex_start = start;
        self.draw.vertex_count = count;
    }

    pub(crate) fn vertex_buffer(&mut self, slot: usize, mut buffer: Buffer, stride: u32) {
        buffer.attr_stride = stride;
        self.state.vs.buffers[slot].write(buffer);
    }

    pub(crate) fn fragment_buffer(&mut self, slot: usize, buffer: Buffer) {
        self.state.fs.buffers[slot].write(buffer);
    }

    pub(crate) fn sampler(&mut self, slot: usize, sampler: crate::texture::Sampler) {
        self.state.fs.samplers[slot].write(sampler);
    }

    pub(crate) fn bias(&mut self, bias: f32, slope: f32, clamp: f32) {
        self.state.depth_bias = bias;
        self.state.depth_slope = slope;
        // mfcs_render.h checks the bias clamp after the depth clamp
        // selector and its padding in this opaque state projection.
        let start = 9640 - offset_of!(State, clamp);
        self.state.clamp[start..start + 4].write_copy_of_slice(&clamp.to_ne_bytes());
    }

    pub(crate) fn texture(&mut self, slot: usize, texture: Texture) {
        self.state.fs.textures[slot].write(texture);
    }

    pub(crate) fn depth(&mut self, compare: u8, write: u8) {
        self.state.depth_compare = compare;
        self.state.depth_write = write;
    }

    pub(crate) fn bounds(&mut self, enabled: u8, min: f32, max: f32) {
        // mfcs_render.h checks these absolute offsets. The production
        // projection leaves this portion of the configuration opaque.
        self.state.depth_bounds = enabled;
        for (offset, value) in [(9648, min), (9652, max)] {
            let start = offset - offset_of!(State, config);
            for (i, byte) in value.to_ne_bytes().into_iter().enumerate() {
                self.state.config[start + i].write(byte);
            }
        }
    }

    pub(crate) fn upload(&mut self, vertex: bool, slot: usize, bytes: &[f32]) {
        let stage = if vertex {
            &mut self.state.vs
        } else {
            &mut self.state.fs
        };
        stage.buffers[slot].write(Buffer::upload(
            bytes.as_ptr().cast(),
            size_of_val(bytes) as u32,
        ));
    }

    /// # Safety
    /// Retain the pipeline, pass and complete contents of all bound
    /// allocations, including the borrowed upload slices, through the draw.
    pub(crate) unsafe fn submit(&self, pass: Ptr, error: &mut [u8]) -> bool {
        // SAFETY: Both records and their borrowed data are live, the error
        // output is disjoint, and the pass remains open until return.
        unsafe {
            mfrp_draw(
                pass,
                &self.state,
                &self.draw,
                error.as_mut_ptr(),
                error.len(),
            ) != 0
        }
    }
}
