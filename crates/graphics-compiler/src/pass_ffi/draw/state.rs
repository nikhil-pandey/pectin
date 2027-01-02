//! A single locked subdraw. Read client fields individually through raw
//! pointers, including after each stencil update to the private draw state.

use super::{Buffers, Native, Step, Textures, VertexLayout, Wrappers};
use crate::compiler::BUFFERS;
use crate::render::{Color, DrawTarget, MetalStencil, raster};
use crate::resources::{self, BoundDraw};
use crate::texture::{INLINE, Key, SLOTS, Sampler, tmu::Unit};
use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, offset_of};

#[cfg(native_config_test)]
pub(crate) mod config;
#[cfg(native_mfcs_test)]
pub(crate) mod mfcs;

#[repr(C)]
pub(crate) struct Stage {
    pub(crate) buffers: Buffers,
    pub(crate) textures: Textures,
    pub(crate) samplers: [MaybeUninit<Sampler>; SLOTS],
}

#[repr(C)]
pub(crate) struct State {
    pub(crate) pipeline: *const c_void,
    pub(crate) vs: Stage,
    pub(crate) fs: Stage,
    viewport: [f64; 6],
    has_scissor: u8,
    scissor: [u32; 4],
    cull_mode: u8,
    winding: u8,
    depth_compare: u8,
    depth_write: u8,
    stencil_enabled: u8,
    stencil_front: MaybeUninit<MetalStencil>,
    stencil_back: MaybeUninit<MetalStencil>,
    stencil_ref_front: u32,
    stencil_ref_back: u32,
    blend: [MaybeUninit<u8>; 20],
    depth_bias: f32,
    depth_slope: f32,
    clamp: [MaybeUninit<u8>; 8],
    depth_bounds: u8,
    depth_bounds_min: MaybeUninit<f32>,
    depth_bounds_max: MaybeUninit<f32>,
    pub(crate) raster_fragment_mask: u32,
    pub(crate) fs_config_size: u8,
    pub(crate) fs_config: [MaybeUninit<u8>; 64],
    pub(crate) fs_values: u8,
    pub(crate) used: *const super::Buffer,
    pub(crate) used_count: u32,
    visibility: u32,
    fill_mode: u8,
    provoking_last: u8,
    other: [MaybeUninit<u8>; 11],
    pub(crate) stencil_step: u8,
}

#[repr(C)]
pub(super) struct Draw {
    pub(super) primitive: u8,
    vertex_start: u32,
    pub(super) vertex_count: u32,
    pub(super) instance_count: u32,
    base_instance: u32,
    pub(super) indexed: u8,
    index_type: u8,
    pub(super) index: MaybeUninit<super::Buffer>,
    pub(super) base_vertex: i32,
}

#[cfg(native_pipeline_test)]
pub(crate) enum FixtureInput<'a> {
    Texture(&'a crate::pass::Texture),
    #[cfg(feature = "comparison")]
    Arguments(super::Buffer, &'a [super::Buffer]),
    #[cfg(feature = "comparison")]
    Vertices(&'a [u8], u32),
    #[cfg(native_shared_jobs)]
    Shared(&'a [[f32; 5]; 3], [u32; 4]),
    #[cfg(native_split_pass)]
    Split {
        buffers: Vec<(usize, usize, super::Buffer)>,
        textures: Option<&'a [crate::pass::Texture; 4]>,
    },
}

/// # Safety
/// Supply a live matching pass, pipeline and resources for this one draw.
#[cfg(native_pipeline_test)]
pub(crate) unsafe fn fixture_draw(
    pass: *mut c_void,
    pipeline: *mut c_void,
    input: FixtureInput<'_>,
    viewport: [f64; 6],
    error: &mut [u8],
) -> bool {
    // SAFETY: mfcs.h borrows the descriptors only through the call.
    unsafe extern "C" {
        fn mfrp_draw(
            pass: *mut c_void,
            state: &State,
            draw: &Draw,
            error: *mut u8,
            capacity: usize,
        ) -> core::ffi::c_int;
    }
    // SAFETY: Both C records contain numbers, raw pointers and optional
    // slots. Their zero state disables all unbound inputs and raster flags.
    let (mut state, mut draw): (State, Draw) = unsafe { core::mem::zeroed() };
    state.pipeline = pipeline;
    state.viewport = viewport;
    state.depth_compare = 7;
    draw.primitive = 3;
    draw.vertex_count = 3;
    draw.instance_count = 1;
    match input {
        #[cfg(native_split_pass)]
        FixtureInput::Split { buffers, textures } => {
            let stages = [&mut state.vs, &mut state.fs];
            for (stage, slot, binding) in buffers {
                stages[stage].buffers[slot].write(binding);
            }
            if let Some(textures) = textures {
                for (slot, texture) in state.fs.textures.iter_mut().zip(textures) {
                    slot.write(*texture);
                }
                state.stencil_enabled = 1;
                state.stencil_front.write(MetalStencil::split_face());
                state.stencil_back.write(MetalStencil::split_face());
                draw.primitive = 4;
                draw.vertex_count = 4;
            } else {
                state.depth_compare = 1;
                state.depth_write = 1;
                draw.instance_count = 3;
            }
        }
        FixtureInput::Texture(texture) => {
            state.fs.textures[0].write(*texture);
        }
        #[cfg(feature = "comparison")]
        FixtureInput::Arguments(buffer, used) => {
            state.vs.buffers[0].write(buffer);
            state.used = used.as_ptr();
            state.used_count = used.len() as u32;
        }
        #[cfg(feature = "comparison")]
        FixtureInput::Vertices(bytes, visibility) => {
            state.vs.buffers[0].write(super::Buffer {
                bytes: bytes.as_ptr().cast(),
                bytes_len: bytes.len() as u32,
                ..super::Buffer::default()
            });
            state.visibility = visibility;
        }
        #[cfg(native_shared_jobs)]
        FixtureInput::Shared(vertices, scissor) => {
            state.depth_compare = 0;
            state.has_scissor = 1;
            state.scissor = scissor;
            state.vs.buffers[0].write(super::Buffer {
                bytes: vertices.as_ptr().cast(),
                bytes_len: size_of_val(vertices) as u32,
                ..super::Buffer::default()
            });
        }
    }
    // SAFETY: The pass owns the draw and the caller retains the bindings.
    unsafe { mfrp_draw(pass, &state, &draw, error.as_mut_ptr(), error.len()) != 0 }
}

#[repr(C)]
pub(super) struct Inputs {
    pub(super) state: *const State,
    pub(super) draw: *const Draw,
    colors: *const [MaybeUninit<Color>; 8],
    formats: *const [MaybeUninit<u32>; 8],
    stride: *const u32,
    ubos: *const *const *const c_void,
    pub(super) zero: *const *const c_void,
    pub(super) indices: *const [u8; 16],
    pub(super) layouts: *const [MaybeUninit<VertexLayout>; BUFFERS],
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) mip_used: u32,
    pub(super) raster: u32,
    targets: u32,
    pub(super) attributes: u32,
    pub(super) vertex_buffers: u32,
    pub(super) fragment_buffers: u32,
    pub(super) vertex_textures: u32,
    pub(super) fragment_textures: u32,
    pub(super) vertex_read_only: bool,
    pub(super) fragment_read_only: bool,
    pub(super) tracing: bool,
    pub(super) logging: bool,
    software: bool,
    has_zs: bool,
    has_depth: bool,
    has_stencil: bool,
    pub(super) units: *const Unit,
    pub(super) samplers: *const [Key; SLOTS + INLINE],
    pub(super) name: *const c_char,
    pub(super) target: *const *mut super::Bo,
    pub(super) instructions: u32,
    pub(super) first_offset: u32,
    pub(super) first_components: u8,
    pub(super) fixed: bool,
}

const _: () = {
    assert!(size_of::<Stage>() == 4752 && align_of::<Stage>() == 8);
    assert!(offset_of!(Stage, buffers) == 0 && offset_of!(Stage, textures) == 1488);
    assert!(offset_of!(Stage, samplers) == 4432 && offset_of!(State, pipeline) == 0);
    assert!(size_of::<State>() == 9760 && align_of::<State>() == 8);
    assert!(offset_of!(State, vs) == 8 && offset_of!(State, fs) == 4760);
    assert!(offset_of!(State, viewport) == 9512 && offset_of!(State, has_scissor) == 9560);
    assert!(offset_of!(State, scissor) == 9564 && offset_of!(State, cull_mode) == 9580);
    assert!(offset_of!(State, winding) == 9581 && offset_of!(State, depth_compare) == 9582);
    assert!(offset_of!(State, depth_write) == 9583 && offset_of!(State, stencil_enabled) == 9584);
    assert!(offset_of!(State, stencil_front) == 9585 && offset_of!(State, stencil_back) == 9591);
    assert!(
        offset_of!(State, stencil_ref_front) == 9600 && offset_of!(State, stencil_ref_back) == 9604
    );
    assert!(offset_of!(State, depth_bias) == 9628 && offset_of!(State, depth_slope) == 9632);
    assert!(
        offset_of!(State, depth_bounds_min) == 9648 && offset_of!(State, depth_bounds_max) == 9652
    );
    assert!(
        offset_of!(State, raster_fragment_mask) == 9656
            && offset_of!(State, fs_config_size) == 9660
    );
    assert!(offset_of!(State, fs_config) == 9661 && offset_of!(State, fs_values) == 9725);
    assert!(offset_of!(State, used) == 9728 && offset_of!(State, used_count) == 9736);
    assert!(offset_of!(State, depth_bounds) == 9644 && offset_of!(State, visibility) == 9740);
    assert!(offset_of!(State, fill_mode) == 9744 && offset_of!(State, provoking_last) == 9745);
    assert!(offset_of!(State, stencil_step) == 9757);
    assert!(size_of::<Draw>() == 80 && align_of::<Draw>() == 8);
    assert!(offset_of!(Draw, primitive) == 0 && offset_of!(Draw, vertex_start) == 4);
    assert!(offset_of!(Draw, vertex_count) == 8 && offset_of!(Draw, instance_count) == 12);
    assert!(offset_of!(Draw, base_instance) == 16 && offset_of!(Draw, indexed) == 20);
    assert!(offset_of!(Draw, index_type) == 21 && offset_of!(Draw, base_vertex) == 72);
    assert!(offset_of!(Draw, index) == 24);
    assert!(size_of::<Inputs>() == 168 && align_of::<Inputs>() == 8);
    assert!(offset_of!(Inputs, state) == 0 && offset_of!(Inputs, draw) == 8);
    assert!(offset_of!(Inputs, colors) == 16 && offset_of!(Inputs, formats) == 24);
    assert!(offset_of!(Inputs, stride) == 32 && offset_of!(Inputs, ubos) == 40);
    assert!(offset_of!(Inputs, zero) == 48 && offset_of!(Inputs, indices) == 56);
    assert!(offset_of!(Inputs, layouts) == 64);
    assert!(offset_of!(Inputs, width) == 72 && offset_of!(Inputs, height) == 76);
    assert!(offset_of!(Inputs, mip_used) == 80 && offset_of!(Inputs, raster) == 84);
    assert!(offset_of!(Inputs, targets) == 88 && offset_of!(Inputs, attributes) == 92);
    assert!(
        offset_of!(Inputs, vertex_buffers) == 96 && offset_of!(Inputs, fragment_buffers) == 100
    );
    assert!(
        offset_of!(Inputs, vertex_textures) == 104 && offset_of!(Inputs, fragment_textures) == 108
    );
    assert!(
        offset_of!(Inputs, vertex_read_only) == 112
            && offset_of!(Inputs, fragment_read_only) == 113
    );
    assert!(offset_of!(Inputs, tracing) == 114 && offset_of!(Inputs, logging) == 115);
    assert!(offset_of!(Inputs, software) == 116 && offset_of!(Inputs, has_zs) == 117);
    assert!(offset_of!(Inputs, has_depth) == 118 && offset_of!(Inputs, has_stencil) == 119);
    assert!(offset_of!(Inputs, units) == 120 && offset_of!(Inputs, samplers) == 128);
    assert!(offset_of!(Inputs, name) == 136 && offset_of!(Inputs, target) == 144);
    assert!(offset_of!(Inputs, instructions) == 152 && offset_of!(Inputs, first_offset) == 156);
    assert!(offset_of!(Inputs, first_components) == 160 && offset_of!(Inputs, fixed) == 161);
};

impl super::Recording {
    /// # Safety
    /// Supply the complete draw-local state slot and a disjoint, writable
    /// copy. Only active stencil output requires initialized face fields.
    pub(super) unsafe fn prepare_stencil(&self, batch: &mut super::Batch) {
        // SAFETY: The caller retains the original state through the draw.
        let state = unsafe { *self.state };
        // SAFETY: A shader with stencil output reads the enable flag first.
        batch.stencil = batch.stencil && unsafe { (*state).stencil_enabled != 0 };
        if !batch.stencil {
            return;
        }
        // SAFETY: Preserve every byte, including inactive fields, without
        // interpreting the full state. The private copy outlives all subdraws.
        unsafe {
            state.copy_to_nonoverlapping(self.stencil, 1);
            let front = (*state).stencil_front.as_ptr();
            let back = (*state).stencil_back.as_ptr();
            batch.front_compare = (*front).compare;
            batch.back_compare = (*back).compare;
            batch.front_pass = (*front).pass;
            batch.back_pass = (*back).pass;
            batch.depth_compare = (*state).depth_compare;
            batch.depth_bounds = (*state).depth_bounds != 0;
            batch.front_mask = (*front).write_mask;
            batch.back_mask = (*back).write_mask;
            batch.depth_write = (*state).depth_write != 0;
            *self.state = self.stencil;
        }
    }

    /// # Safety
    /// Only call for a copied stencil state, between subdraws with no
    /// outstanding borrows of its fields. The client state stays immutable.
    pub(super) unsafe fn apply_stencil(&self, step: crate::render::StencilStep) {
        let state = self.stencil;
        // SAFETY: The copy is exclusive to the encoder. Both faces start
        // with the client's initial masks and operations.
        unsafe {
            (*state).stencil_step = step.number;
            (*state).stencil_ref_back = step.reference.into();
            (*state).stencil_ref_front = step.reference.into();
            (*state).depth_write = step.depth_write;
            (*(*state).stencil_front.as_mut_ptr()).write_mask = step.front;
            (*(*state).stencil_back.as_mut_ptr()).write_mask = step.back;
        }
    }
}

// Only constructed from the locked inputs callback, after the variant
// is bound. Drop the entire view before Finish releases the draw tables.
pub(super) struct Frame {
    inputs: Inputs,
    wrappers: Wrappers,
    viewport: raster::Viewport,
    encoded: Option<u32>,
}

impl Frame {
    pub(super) fn begin(native: &Native<'_>) -> Option<Self> {
        // SAFETY: The current variant, pipeline and pass remain stationary
        // until the matching Finish on this thread.
        let inputs = unsafe { (native.ops.inputs)(native.context, super::v3d::tracing()) };
        if !native.parameters(&inputs) {
            return None;
        }
        // SAFETY: The draw and its shadow request share the locked pass.
        let wrappers = unsafe { native.copies.wrappers() };
        Some(Self {
            inputs,
            wrappers,
            viewport: raster::Viewport::default(),
            encoded: None,
        })
    }

    pub(super) fn step(&mut self, native: &Native<'_>, step: Step, arg: u32) -> u32 {
        let inputs = &self.inputs;
        match step {
            Step::BindVertex => native.stage(inputs, &self.wrappers, true).into(),
            Step::BindFragment => native.stage(inputs, &self.wrappers, false).into(),
            Step::BindUsed => native.used(inputs, &self.wrappers, arg != 0).into(),
            Step::BindTexture => native.texture(inputs, arg).into(),
            Step::Targets => inputs.targets(native),
            Step::Viewport => {
                self.viewport = inputs.viewport(native);
                (!self.viewport.empty).into()
            }
            // SAFETY: Only a nonempty viewport needs a visibility offset.
            Step::Visibility => unsafe { (*inputs.state).visibility },
            Step::Counter => {
                let r = &native.recording;
                // SAFETY: The locked pass retains all selected counters.
                // This encoder owns the current draw and diagnostic span.
                unsafe { super::super::counters::bind(r.pass, r.draw, arg, r.error.cast(), r.size) }
                    .into()
            }
            Step::Vertices => {
                // Wrapping the optional index precedes raster and attribute setup.
                (native.perform(step, arg) != 0 && native.vertices(inputs, &self.wrappers)).into()
            }
            Step::HasRoom => {
                // SAFETY: The locked pass owns the current job and both
                // control lists, including after a split.
                unsafe { super::v3d::has_room(native.recording.job(), 8192, arg) }.into()
            }
            Step::Buffers => {
                // Publish the active texture prefix before the final count.
                native.perform(step, arg);
                let (current, new) = native.buffers();
                current.wrapping_add(new)
            }
            Step::Encode => {
                let recording = &native.recording;
                // SAFETY: The locked pass owns the initialized job and
                // mappings. All bindings survive submission and completion.
                self.encoded =
                    unsafe { super::v3d::encode_compiler_draw(recording.job(), recording.draw) };
                self.encoded.is_some().into()
            }
            Step::MarkWrite => {
                // SAFETY: The successful draw owns this pass under the compiler lock.
                unsafe { (*native.recording.pass).writes_memory = true };
                1
            }
            Step::BoundsSlot => {
                // SAFETY: Sample the locked pass after encoding. Only a
                // single-job pass has an unambiguous draw position.
                if unsafe { (*native.recording.pass).njobs } == 1 {
                    self.encoded.unwrap_or_default()
                } else {
                    0
                }
            }
            Step::Fixed => self.fixed(native, arg).into(),
            Step::Clip => {
                let [x0, y0, x1, y1] = self.viewport.scissor;
                if self.viewport.has_scissor
                    && resources::partial_clip(inputs.width, inputs.height, x0, y0, x1, y1)
                {
                    native.perform(step, arg);
                }
                1
            }
            _ => native.perform(step, arg),
        }
    }

    fn fixed(&self, native: &Native<'_>, slot: u32) -> bool {
        let p = &self.inputs;
        let [x, y, w, h, ..] = self.viewport.viewport;
        // SAFETY: The draw is encoded. The current stride and UBO table
        // are initialized, and only an indexed draw needs an index type.
        unsafe {
            let d = p.draw;
            let indexed = (*d).indexed != 0;
            let draw = BoundDraw {
                viewport: [x, y, w, h],
                width: p.width,
                height: p.height,
                vertices: (*d).vertex_count,
                stride: *p.stride,
                instances: (*d).instance_count,
                primitive: (*d).primitive,
                index_type: if indexed { (*d).index_type } else { 0 },
                offset: (*d).vertex_start != 0 || (*d).base_vertex != 0 || (*d).base_instance != 0,
            };
            let matrix = *(*p.ubos).add(2);
            let layout = super::super::fixed_layout(
                draw,
                indexed,
                !matrix.is_null(),
                matrix == *p.zero,
                &(*p.state).vs.buffers,
            );
            if layout.valid {
                (native.ops.fixed)(native.context, slot, layout);
                true
            } else {
                false
            }
        }
    }
}

impl Inputs {
    fn targets(&self, native: &Native<'_>) -> u32 {
        let log = self.logging.then(|| {
            crate::render::draw::texture_log(self.fragment_textures, |slot| {
                // SAFETY: Logging includes these fields in selected slots
                // even when no texture is bound.
                unsafe {
                    let t = (*self.state).fs.textures[slot].as_ptr();
                    ((*t).pixel_format, (*t).width, (*t).height)
                }
            })
        });
        let mut targets: [DrawTarget; 8] = Default::default();
        for (index, target) in targets.iter_mut().take(self.targets as usize).enumerate() {
            // SAFETY: Only the active pipeline color prefix is initialized.
            unsafe {
                *target = (*self.colors)[index]
                    .assume_init_ref()
                    .target((*self.formats)[index].assume_init(), self.software);
            }
        }
        // SAFETY: Native code copies the target table and consumes the
        // optional NUL-terminated log during this callback.
        unsafe { (native.ops.targets)(native.context, &targets, log.as_ref()) }
    }

    fn viewport(&self, native: &Native<'_>) -> raster::Viewport {
        let s = self.state;
        // SAFETY: Only active scissor fields are initialized. Width zero
        // suppresses even the height read, and empty rectangles need no origin.
        let viewport = unsafe {
            let enabled = (*s).has_scissor != 0;
            let width = if enabled { (*s).scissor[2] } else { 0 };
            let height = if width != 0 { (*s).scissor[3] } else { 0 };
            let scissor = if height != 0 { (*s).scissor } else { [0; 4] };
            raster::viewport((*s).viewport, enabled, scissor)
        };
        let depth = (!viewport.empty && self.has_zs).then(|| {
            // SAFETY: Only a nonempty depth/stencil job consumes these
            // fields. Attachment-specific flags use short-circuit reads.
            unsafe {
                raster::depth_stencil(
                    self.has_depth,
                    self.has_stencil,
                    (*s).depth_compare,
                    self.has_depth && (*s).depth_write != 0,
                    self.has_depth && (*s).depth_bounds != 0,
                    self.has_stencil && (*s).stencil_enabled != 0,
                    [(*s).depth_bias, (*s).depth_slope],
                )
            }
        });
        let faces = depth.as_ref().filter(|d| d.stencil_enable).map(|_| {
            // SAFETY: Enabled stencil supplies both complete faces and references.
            unsafe {
                raster::stencil_faces(
                    (*s).stencil_front.assume_init_read(),
                    (*s).stencil_back.assume_init_read(),
                    (*s).stencil_ref_front,
                    (*s).stencil_ref_back,
                )
            }
        });
        // SAFETY: Publish only the active fields. No pointers escape the call.
        unsafe { (native.ops.viewport)(native.context, &viewport, depth.as_ref(), faces.as_ref()) };
        viewport
    }

    pub(super) fn raster(&self) -> raster::Raster {
        let s = self.state;
        let d = self.draw;
        // SAFETY: Only indexed draws supply an initialized index type.
        // The native vertex step has already checked their index handle.
        unsafe {
            raster::raster(
                (*s).cull_mode,
                (*s).winding,
                (*s).provoking_last != 0,
                (*s).fill_mode,
                if (*d).indexed != 0 {
                    (*d).index_type
                } else {
                    0
                },
            )
        }
    }
}
