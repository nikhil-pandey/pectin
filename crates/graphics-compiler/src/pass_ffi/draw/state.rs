//! A single locked subdraw. Read client fields individually through raw
//! pointers, including after each stencil update to the private draw state.

use super::{
    Buffers, Encoder, PipelineStorage, Step, Textures, VertexLayout, Wrappers, v3d, variants,
};
use crate::compiler::BUFFERS;
use crate::compiler_ffi::startup;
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
    has_blend_color: u8,
    blend_color: [f32; 4],
    depth_bias: f32,
    depth_slope: f32,
    depth_clamp: u8,
    depth_bias_clamp: f32,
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
    restart: u8,
    line_width: f32,
    point_size: f32,
    flip_point_coord: u8,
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
    unsafe { super::encode(pass.cast(), &state, &draw, error.as_mut_ptr(), error.len()) }
}

pub(super) struct Inputs {
    pub(super) state: *const State,
    pub(super) draw: *const Draw,
    colors: *const [MaybeUninit<Color>; 8],
    formats: *const [MaybeUninit<u32>; 8],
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
    assert!(offset_of!(State, has_blend_color) == 9608 && offset_of!(State, blend_color) == 9612);
    assert!(offset_of!(State, depth_clamp) == 9636 && offset_of!(State, depth_bias_clamp) == 9640);
    assert!(offset_of!(State, restart) == 9746 && offset_of!(State, line_width) == 9748);
    assert!(offset_of!(State, point_size) == 9752 && offset_of!(State, flip_point_coord) == 9756);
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
};

impl super::Recording {
    /// # Safety
    /// Supply the complete draw-local state slot and a disjoint, writable
    /// copy. Only active stencil output requires initialized face fields.
    pub(super) unsafe fn prepare_stencil(&mut self, batch: &mut super::Batch) {
        let state = self.state;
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
            self.state = self.stencil;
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

impl Encoder<'_> {
    /// # Safety
    /// Only call for a nonempty draw. Retain its exclusive scratch slots
    /// through selection. No borrows survive the next stencil step.
    pub(super) unsafe fn selection(&self) -> variants::Draw {
        let r = &self.recording;
        let ctx = self.scratch;
        // SAFETY: The retained state has initialized primitive settings.
        // Each output points to a disjoint slot in the same draw.
        unsafe {
            variants::Draw {
                pipeline: r.pipeline,
                state: r.state.cast(),
                key: &raw mut (*ctx).key,
                original: &raw mut (*ctx).samplers,
                selected: &raw mut (*ctx).selected,
                primitive: (*ctx).primitive.as_mut_ptr(),
                error: r.error,
                size: r.size,
                metal: (*r.source).primitive,
                fill: (*r.state).fill_mode,
                flip: (*r.state).flip_point_coord != 0,
                restart: (*r.state).restart,
            }
        }
    }

    /// # Safety
    /// Supply a prepared draw with a published variant, under the compiler
    /// lock. Retain the pipeline and stage descriptors until Finish.
    unsafe fn inputs(&self) -> Inputs {
        use core::sync::atomic::Ordering;
        let r = &self.recording;
        let p = r.pipeline.cast::<PipelineStorage>();
        let pass = r.pass;
        let ctx = self.scratch;
        let variant = self.variant();
        let tracing = v3d::tracing();
        // SAFETY: Only the published variant and immutable pipeline fields
        // are read. Pass and scratch remain stationary through Finish.
        unsafe {
            let (_, has_zs) = v3d::job_attachments(r.job());
            let prefix = &(*p).prefix;
            Inputs {
                state: r.state,
                draw: r.source,
                colors: (&raw const (*p).color).cast(),
                formats: (&raw const (*p).rt_fmt).cast(),
                indices: &raw const (*p).attr_buf,
                layouts: (&raw const (*p).layout).cast(),
                width: (*pass).width,
                height: (*pass).height,
                mip_used: (*variant).mip_used,
                raster: if tracing {
                    (*ctx).key.assume_init_ref().raster_mask
                } else {
                    0
                },
                targets: (*p).nrt,
                attributes: (*p).nattrs,
                vertex_buffers: prefix.vs.info.buffer_mask(),
                fragment_buffers: prefix.fs.info.buffer_mask(),
                vertex_textures: prefix.vs.tex_mask,
                fragment_textures: prefix.fs.tex_mask,
                vertex_read_only: prefix.vs.read_only.load(Ordering::SeqCst),
                fragment_read_only: prefix.fs.read_only.load(Ordering::SeqCst),
                tracing,
                logging: !(*startup::state().stream).is_null(),
                software: (*p).nrt != 0 && (*p).ms.software_blend,
                has_zs,
                has_depth: has_zs && (*pass).has_depth,
                has_stencil: has_zs && (*pass).has_stencil,
                units: (*variant).units.as_ptr(),
                samplers: (*ctx).samplers.as_ptr(),
                name: r.name,
                target: &raw const (*pass).rts[0].surf.bo,
                instructions: (*variant).program.counts().2,
                first_offset: (*p).attr_off[0],
                first_components: (*p).attr_comps[0],
                fixed: prefix.fixed,
            }
        }
    }

    fn vertices_state(&self) {
        let r = &self.recording;
        let p = r.pipeline.cast::<PipelineStorage>();
        // SAFETY: The locked encoder owns the initialized draw. The
        // successful selection filled the primitive and retained all inputs.
        unsafe {
            let d = &mut *r.draw;
            d.prim_type = (*self.scratch).primitive.assume_init_ref().kind;
            d.first_vertex = (*r.source).vertex_start;
            d.vertex_count = (*r.source).vertex_count;
            d.instance_count = (*r.source).instance_count;
            d.first_instance = (*r.source).base_instance;
            d.base_vertex = (*r.source).base_vertex;
            d.opengl_depth = (*p).opengl;
            d.line_width = (*r.state).line_width;
            d.point_size = (*r.state).point_size;
            d.has_sample_mask = (*p).has_sample_mask;
            d.sample_mask = (*p).sample_mask;
            d.sample_coverage = (*p).sample_coverage;
        }
    }
}

// Only constructed from the locked inputs, after the variant
// is bound. Drop the entire view before Finish releases the draw tables.
pub(super) struct Frame {
    inputs: Inputs,
    wrappers: Wrappers,
    viewport: raster::Viewport,
    encoded: Option<u32>,
}

impl Frame {
    pub(super) fn begin(encoder: &Encoder<'_>) -> Option<Self> {
        // SAFETY: The current variant, pipeline and pass remain stationary
        // until the matching Finish on this thread.
        let inputs = unsafe { encoder.inputs() };
        if !encoder.parameters(&inputs) {
            return None;
        }
        // SAFETY: The draw and its shadow request share the locked pass.
        let wrappers = unsafe { encoder.copies.wrappers() };
        Some(Self {
            inputs,
            wrappers,
            viewport: raster::Viewport::default(),
            encoded: None,
        })
    }

    pub(super) fn step(&mut self, encoder: &Encoder<'_>, step: Step, arg: u32) -> u32 {
        let inputs = &self.inputs;
        match step {
            Step::BindVertex => encoder.stage(inputs, &self.wrappers, true).into(),
            Step::BindFragment => encoder.stage(inputs, &self.wrappers, false).into(),
            Step::BindUsed => encoder.used(inputs, &self.wrappers, arg != 0).into(),
            Step::BindTexture => encoder.texture(inputs, arg).into(),
            Step::Targets => inputs.targets(encoder),
            Step::Viewport => {
                self.viewport = inputs.viewport(encoder);
                (!self.viewport.empty).into()
            }
            // SAFETY: Only a nonempty viewport needs a visibility offset.
            Step::Visibility => unsafe { (*inputs.state).visibility },
            Step::Counter => {
                let r = &encoder.recording;
                // SAFETY: The locked pass retains all selected counters.
                // This encoder owns the current draw and diagnostic span.
                unsafe {
                    super::super::counters::bind(r.pass, r.draw.cast(), arg, r.error.cast(), r.size)
                }
                .into()
            }
            Step::Vertices => {
                // Wrapping the optional index precedes raster and attribute setup.
                encoder.vertices_state();
                encoder.vertices(inputs, &self.wrappers).into()
            }
            Step::HasRoom => {
                // SAFETY: The locked pass owns the current job and both
                // control lists, including after a split.
                unsafe { super::v3d::has_room(encoder.recording.job(), 8192, arg) }.into()
            }
            Step::Buffers => {
                // SAFETY: The successful texture loop initialized each unit.
                unsafe { (*encoder.recording.draw).num_textures = (*encoder.variant()).nunits };
                let (current, new) = encoder.buffers();
                current.wrapping_add(new)
            }
            Step::Encode => {
                let recording = &encoder.recording;
                // SAFETY: The locked pass owns the initialized job and
                // mappings. All bindings survive submission and completion.
                self.encoded =
                    unsafe { v3d::encode_compiler_draw(recording.job(), recording.draw.cast()) };
                self.encoded.is_some().into()
            }
            Step::MarkWrite => {
                // SAFETY: The successful draw owns this pass under the compiler lock.
                unsafe { (*encoder.recording.pass).writes_memory = true };
                1
            }
            Step::BoundsSlot => {
                // SAFETY: Sample the locked pass after encoding. Only a
                // single-job pass has an unambiguous draw position.
                if unsafe { (*encoder.recording.pass).njobs } == 1 {
                    self.encoded.unwrap_or_default()
                } else {
                    0
                }
            }
            Step::Fixed => self.fixed(encoder, arg).into(),
            Step::Clip => {
                let [x0, y0, x1, y1] = self.viewport.scissor;
                if self.viewport.has_scissor
                    && resources::partial_clip(inputs.width, inputs.height, x0, y0, x1, y1)
                {
                    // SAFETY: Only a first-job slot below 64 reaches Clip.
                    // mf_rect stores the same scissor bits as signed values.
                    unsafe {
                        (*encoder.recording.pass).qc[arg as usize].clip =
                            [x0 as i32, y0 as i32, x1 as i32, y1 as i32];
                    }
                }
                1
            }
            _ => 0,
        }
    }

    fn fixed(&self, encoder: &Encoder<'_>, slot: u32) -> bool {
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
                stride: (*encoder.recording.draw).vb.stride,
                instances: (*d).instance_count,
                primitive: (*d).primitive,
                index_type: if indexed { (*d).index_type } else { 0 },
                offset: (*d).vertex_start != 0 || (*d).base_vertex != 0 || (*d).base_instance != 0,
            };
            let matrix = (*(*encoder.scratch).ubos)[2];
            let layout = super::super::fixed_layout(
                draw,
                indexed,
                !matrix.is_null(),
                matrix == (*encoder.recording.pass).zero_bo,
                &(*p.state).vs.buffers,
            );
            if layout.valid {
                let encoded = &*encoder.recording.draw;
                let ctx = encoder.scratch;
                (*encoder.recording.pass).qc[slot as usize] = super::super::bounds::Draw {
                    strip: layout.strip,
                    vertex: encoded.vb.bo,
                    matrix,
                    index: encoded.index_bo,
                    voff: encoded.vb.offset,
                    moff: (*(*ctx).offsets)[2],
                    ioff: encoded.index_offset,
                    count: (*d).vertex_count,
                    index_bytes: u32::from(layout.index_bytes),
                    vertex_bytes: layout.vertex_bytes,
                    clip: [0; 4],
                };
                true
            } else {
                false
            }
        }
    }
}

impl Inputs {
    fn targets(&self, encoder: &Encoder<'_>) -> u32 {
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
        // SAFETY: The pass and selected variant are retained under the
        // lock. The target array has the mf_draw_rt layout and lives in
        // draw-local storage until Finish. The optional log is terminated.
        unsafe {
            let r = &encoder.recording;
            if let Some(text) = log {
                (startup::state().log)(
                    c"mfrp:  draw %s v%u (%u vertices, %u instances) fs textures%s".as_ptr(),
                    r.name,
                    (*encoder.variant()).serial,
                    (*self.draw).vertex_count,
                    (*self.draw).instance_count,
                    text.as_ptr().cast::<c_char>(),
                );
            }
            (*encoder.scratch).targets = targets;
            (*r.draw).rt = (*encoder.scratch).targets.as_ptr().cast();
            v3d::job_attachments(r.job()).0
        }
    }

    fn viewport(&self, encoder: &Encoder<'_>) -> raster::Viewport {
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
        // SAFETY: The locked draw is exclusive. The descriptor supplies
        // all four blend constants. Read optional bounds only while enabled.
        unsafe {
            let d = &mut *encoder.recording.draw;
            d.has_blend_color = (*s).has_blend_color != 0;
            d.blend_color = (*s).blend_color;
            [d.vp_x, d.vp_y, d.vp_w, d.vp_h, d.vp_zmin, d.vp_zmax] = viewport.viewport;
            d.has_scissor = viewport.has_scissor;
            [d.sc_x0, d.sc_y0, d.sc_x1, d.sc_y1] = viewport.scissor;
            if let Some(zs) = depth {
                d.depth_enable = zs.depth_enable;
                d.depth_write = zs.depth_write;
                d.depth_func = (*s).depth_compare;
                d.depth_clamp = (*s).depth_clamp != 0;
                d.depth_bias_enable = zs.depth_bias_enable;
                d.depth_bias_units = (*s).depth_bias;
                d.depth_bias_factor = (*s).depth_slope;
                d.depth_bias_limit = (*s).depth_bias_clamp;
                d.depth_bounds_enable = zs.depth_bounds_enable;
                if d.depth_bounds_enable {
                    d.depth_bounds_min = (*s).depth_bounds_min.assume_init();
                    d.depth_bounds_max = (*s).depth_bounds_max.assume_init();
                }
                d.stencil_enable = zs.stencil_enable;
                if let Some(faces) = faces {
                    d.stencil_front = faces.front;
                    d.stencil_back = faces.back;
                    d.stencil_two_sided = faces.two_sided;
                }
            }
        }
        viewport
    }

    pub(super) fn raster(&self) -> raster::Raster {
        let s = self.state;
        let d = self.draw;
        // SAFETY: Only indexed draws supply an initialized index type.
        // The vertex step has already checked their index handle.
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
