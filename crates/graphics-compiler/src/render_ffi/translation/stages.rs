//! Stage setup and publication from graphics/compiler/mfcs.c at 9dd5442.
//! The translator owns both stage records until it publishes the pipeline.
//! WindowServer may sample the two read-only flags during translation.

use super::{Context, Descriptor, PipelineStorage};
use crate::compiler_ffi::startup;
use crate::nir_ffi;
use crate::render::ShaderInputs;
use crate::render_ffi::{fixed_position, render_inputs};
use crate::sampling_nir::{
    Alu,
    imageblock::pectin_ib_store_var,
    instruction::{pectin_sample_inline_after_impl, pectin_sample_inline_builder_at},
};
use crate::texture::tmu::DRAW_UNITS;
use crate::tmu_ffi::scan;
use core::ffi::{c_char, c_void};
use core::ptr;
use core::sync::atomic::Ordering;
use pectin_graphics_air::compiler::{Info, Stage};
use pectin_graphics_v3d::compiler::{Builder, set_variable_location, variable_type};

type Handle = *mut c_void;

// SAFETY: Mesa 26.3.2 nir.h and glsl_types.h. compiler_abi.c checks the
// position slot, variable modes, generic input base and metadata mask.
// The GLSL singleton is opaque. Its address remains stable for the process.
unsafe extern "C" {
    static glsl_type_builtin_vec4: u8;
    fn nir_find_variable_with_location(shader: Handle, mode: u32, location: u32) -> Handle;
    fn nir_variable_create(
        shader: Handle,
        mode: u32,
        ty: *const c_void,
        name: *const c_char,
    ) -> Handle;
    safe fn abort() -> !;
}

impl Context {
    /// # Safety
    /// Hold the frontend lock. Keep the selected module, name, linked
    /// functions and packed constants live through the synchronous AIR call.
    pub(super) unsafe fn translate_stage(&mut self, d: &Descriptor, fragment: bool) -> bool {
        let p = self.pipeline.cast::<PipelineStorage>();
        // SAFETY: The frontend owns both unpublished stage slots. Never
        // borrow the entire stage while its read-only flag can be observed.
        let (output, bitcode, size, name, constants, count) = unsafe {
            if fragment {
                (
                    &raw mut (*p).prefix.fs,
                    d.fs_bitcode,
                    d.fs_size,
                    d.fs_name,
                    self.fs_constants,
                    d.fs_linked_count,
                )
            } else {
                (
                    &raw mut (*p).prefix.vs,
                    d.vs_bitcode,
                    d.vs_size,
                    d.vs_name,
                    self.vs_constants,
                    d.vs_linked_count,
                )
            }
        };
        let linked = if count == 0 {
            ptr::null()
        } else {
            // SAFETY: Only the selected stage with a nonzero count is
            // required to initialize its linked-function pointer.
            unsafe {
                d.linked
                    .as_ptr()
                    .cast::<*const c_void>()
                    .add(fragment as usize)
                    .read()
                    .cast()
            }
        };
        // SAFETY: The two output fields are disjoint. The pipeline owns
        // the shared varying table from the first stage through the second.
        unsafe {
            let stage = Stage {
                device: startup::state().device,
                bitcode: bitcode.cast(),
                size,
                name,
                constants: constants.cast(),
                linked,
                count,
                opencl: false,
                info: &raw mut (*output).info,
                shader: &raw mut (*output).template,
                error: self.error,
                capacity: self.size,
            };
            stage.translate(&mut self.varyings)
        }
    }

    /// # Safety
    /// Hold the frontend lock and own an empty fragment slot. V3D needs
    /// a real shader even if Metal only tests or writes depth and stencil.
    pub(super) unsafe fn empty_fragment(&self) -> bool {
        let p = self.pipeline.cast::<PipelineStorage>();
        // SAFETY: The GLSL type reference and device live for the whole
        // translation. Mesa returns the graph to the pipeline for disposal.
        unsafe {
            let builder = Builder::for_stage(startup::state().device, 4, c"null_fragment");
            Info::empty_fragment(&raw mut (*p).prefix.fs.info);
            (*p).prefix.fs.template = builder.shader();
            !builder.shader().is_null()
        }
    }

    /// # Safety
    /// Both templates are private, and the descriptor retains all the
    /// vertex attributes and layouts selected by the vertex input mask.
    pub(super) unsafe fn validate(&self, d: &Descriptor, vertex_only: bool) -> bool {
        let p = self.pipeline.cast::<PipelineStorage>();
        // SAFETY: Rewrite position before checking the shader inputs. The
        // validation walk visits at most 16 distinct attribute locations.
        unsafe {
            (*p).prefix.vertex_only = vertex_only;
            let shader = (*p).prefix.vs.template;
            if vertex_only {
                disable_rasterization(shader);
            }
            let vs = &(*p).prefix.vs.info;
            let fs = &(*p).prefix.fs.info;
            let inputs = ShaderInputs {
                vertex_inputs: vs.vertex_input_mask(),
                fetch: fs.fb_fetch_mask(),
                outputs: fs.render_target_mask(),
                vertex: vs.stage() == 0,
                fragment: fs.stage() == 4,
                deferred: d.defer_translation != 0,
                alpha_to_coverage: (*p).ms.alpha_to_coverage,
                alpha_to_one: (*p).ms.alpha_to_one,
                msaa: (*p).samples == 4,
            };
            let status = render_inputs(
                inputs,
                d,
                || {
                    vs.has_argument_resources()
                        || fs.has_argument_resources()
                        || vs.reads_addresses()
                        || fs.reads_addresses()
                },
                |i| {
                    let input = nir_find_variable_with_location(shader, 4, 15 + u32::from(i));
                    !input.is_null() && nir_ffi::is_float(variable_type(input))
                },
                |i, kind, components| {
                    let attr = &d.state.attr[usize::from(i)];
                    let n = (*p).nattrs as usize;
                    (*p).nattrs += 1;
                    (*p).attr_loc[n] = i;
                    (*p).attr_type[n] = kind;
                    (*p).attr_comps[n] = components;
                    (*p).attr_buf[n] = attr.buffer;
                    (*p).attr_off[n] = attr.offset;
                },
            );
            self.report_inputs(d, (*p).prefix.name.as_ptr(), status)
        }
    }

    /// # Safety
    /// Retain the two exclusive NIR graphs until packing or release,
    /// along with the immutable module that supplies the vertex digest.
    pub(super) unsafe fn inspect(&self, d: &Descriptor) {
        let p = self.pipeline.cast::<PipelineStorage>();
        // SAFETY: The fixed-position bit and resource masks are private
        // until publication. Each independently visible flag is only
        // written once and grants no access to the rest of the stage.
        unsafe {
            let first = if (*p).nattrs == 0 {
                u8::MAX
            } else {
                (*p).attr_loc[0]
            };
            let vs = &raw mut (*p).prefix.vs;
            let fs = &raw mut (*p).prefix.fs;
            fixed_position(d, first, (*vs).info.buffer_mask(), &mut (*p).prefix.fixed);
            for stage in [vs, fs] {
                let read_only = !nir_ffi::writes_memory((*stage).template);
                (*stage).read_only.store(read_only, Ordering::Relaxed);
            }
            let vertex = scan((*vs).template, None).include((*vs).tex_mask, (*vs).smp_mask);
            let fragment = scan((*fs).template, None).include((*fs).tex_mask, (*fs).smp_mask);
            let tmu = scan((*fs).template, Some(DRAW_UNITS as u32));
            (*vs).tex_mask = vertex.textures;
            (*vs).smp_mask = vertex.samplers;
            (*fs).tex_mask = fragment.textures;
            (*fs).smp_mask = fragment.samplers;
            (*fs).tmu_tex_mask = tmu.tmu_textures;
            (*fs).tmu_smp_mask = tmu.tmu_samplers;
            (*fs).tmu_tex_smp = tmu.pairs;
            (startup::state().log)(
                c"mfrp: pipeline %s: VS %u / FS %u LLVM instructions, %u varyings, RTs %u, buffers vs 0x%x fs 0x%x, textures vs 0x%x fs 0x%x, fb fetch 0x%x, attributes %u (AIR translated in %llu ms)".as_ptr(),
                (*p).prefix.name.as_ptr(),
                (*vs).info.instructions(), (*fs).info.instructions(), self.varyings.count(),
                (*p).nrt, (*vs).info.buffer_mask(), (*fs).info.buffer_mask(),
                (*vs).tex_mask, (*fs).tex_mask, (*fs).info.fb_fetch_mask(), (*p).nattrs,
                self.elapsed / 1000,
            );
        }
    }
}

/// # Safety
/// Supply the private translated vertex shader with a live entrypoint.
unsafe fn disable_rasterization(shader: Handle) {
    // SAFETY: Mesa owns the output variable and all definitions added
    // at the end of this entrypoint. Keep vertex buffer writes intact
    // while placing all primitives outside the view volume.
    unsafe {
        let entry = nir_ffi::pectin_sample_inline_shader_get_entrypoint(shader);
        let mut position = nir_find_variable_with_location(shader, 8, 0);
        if position.is_null() {
            position = nir_variable_create(
                shader,
                8,
                (&raw const glsl_type_builtin_vec4).cast(),
                c"air.position".as_ptr(),
            );
            if position.is_null() {
                abort();
            }
            set_variable_location(position, 0);
            nir_ffi::mark_position(shader);
        }
        let mut builder = pectin_sample_inline_builder_at(pectin_sample_inline_after_impl(entry));
        let b = Alu::borrow(&mut builder);
        let value = b.imm_vec4(-3.0, -3.0, -3.0, 1.0);
        pectin_ib_store_var(b.nir, position, value, 0xf);
        nir_ffi::nir_progress(true, entry, nir_ffi::pectin_nir_control_flow);
    }
}
