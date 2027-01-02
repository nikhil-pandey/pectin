//! Fixed shader records from graphics/metal/renderer/draw.h and native/fixed_draw.h
//! at d9d81aee. Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
//! Layouts follow Mesa 26.3.2 src/broadcom/cle/{v3d_packet.xml,gen_pack_header.py}.
//! Copyright (C) 2016 Intel Corporation
//! Copyright (C) 2016 Broadcom
//! SPDX-License-Identifier: MIT
//! See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
use super::{Draw, Program, Renderer, packets};
use crate::fixed_draw::{self, Layout, State};
use core::mem::offset_of;

#[repr(C)]
struct Pipeline {
    coordinate: Program,
    vertex: Program,
    fragment: Program,
}

layout!(Pipeline, 66, 2, coordinate = 0, vertex = 22, fragment = 44);

// SAFETY: fixed_draw.h checks the exact table and stage layout generated
// for the Metal device and the two fixed rendering workloads.
unsafe extern "C" {
    safe static pectin_fixed_pipelines: &'static [Pipeline; 9];
}

record!(Shader, GL_SHADER_STATE_RECORD, 92,
    point_size_in_shaded_vertex_data: bool => 0,
    enable_clipping: bool => 1,
    vertex_id_read_by_coordinate_shader: bool => 2,
    instance_id_read_by_coordinate_shader: bool => 3,
    base_instance_id_read_by_coordinate_shader: bool => 4,
    vertex_id_read_by_vertex_shader: bool => 5,
    instance_id_read_by_vertex_shader: bool => 6,
    base_instance_id_read_by_vertex_shader: bool => 7,
    fragment_shader_does_z_writes: bool => 8,
    turn_off_early_z_test: bool => 9,
    fragment_shader_uses_real_pixel_centre_w_in_addition_to_centroid_w2: bool => 10,
    enable_sample_rate_shading: bool => 11,
    any_shader_reads_hardware_written_primitive_id: bool => 12,
    insert_primitive_id_as_first_varying_to_fragment_shader: bool => 13,
    turn_off_scoreboard: bool => 14,
    do_scoreboard_wait_on_first_thread_switch: bool => 15,
    disable_implicit_point_line_varyings: bool => 16,
    no_prim_pack: bool => 17,
    never_defer_fep_depth_writes: bool => 18,
    number_of_varyings_in_fragment_shader: u32 => 20,
    coordinate_shader_output_vpm_segment_size: u32 => 24,
    min_coord_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size: u32 => 28,
    coordinate_shader_input_vpm_segment_size: u32 => 32,
    min_coord_shader_input_segments_required_in_play: u32 => 36,
    vertex_shader_output_vpm_segment_size: u32 => 40,
    min_vertex_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size: u32 => 44,
    vertex_shader_input_vpm_segment_size: u32 => 48,
    min_vertex_shader_input_segments_required_in_play: u32 => 52,
    fragment_shader_code_address: u32 => 56,
    fragment_shader_4_way_threadable: bool => 60,
    fragment_shader_start_in_final_thread_section: bool => 61,
    fragment_shader_propagate_nans: bool => 62,
    fragment_shader_uniforms_address: u32 => 64,
    vertex_shader_code_address: u32 => 68,
    vertex_shader_4_way_threadable: bool => 72,
    vertex_shader_start_in_final_thread_section: bool => 73,
    vertex_shader_propagate_nans: bool => 74,
    vertex_shader_uniforms_address: u32 => 76,
    coordinate_shader_code_address: u32 => 80,
    coordinate_shader_4_way_threadable: bool => 84,
    coordinate_shader_start_in_final_thread_section: bool => 85,
    coordinate_shader_propagate_nans: bool => 86,
    coordinate_shader_uniforms_address: u32 => 88,
);
record!(DrawIndex, GL_SHADER_STATE_RECORD_DRAW_INDEX, 96,
    point_size_in_shaded_vertex_data: bool => 0,
    enable_clipping: bool => 1,
    vertex_id_read_by_coordinate_shader: bool => 2,
    instance_id_read_by_coordinate_shader: bool => 3,
    base_instance_id_read_by_coordinate_shader: bool => 4,
    cs_basevertex: bool => 5,
    cs_drawindex: bool => 6,
    vertex_id_read_by_vertex_shader: bool => 7,
    instance_id_read_by_vertex_shader: bool => 8,
    base_instance_id_read_by_vertex_shader: bool => 9,
    vs_basevertex: bool => 10,
    vs_drawindex: bool => 11,
    fragment_shader_does_z_writes: bool => 12,
    turn_off_early_z_test: bool => 13,
    fragment_shader_uses_real_pixel_centre_w_in_addition_to_centroid_w2: bool => 14,
    enable_sample_rate_shading: bool => 15,
    any_shader_reads_hardware_written_primitive_id: bool => 16,
    insert_primitive_id_as_first_varying_to_fragment_shader: bool => 17,
    turn_off_scoreboard: bool => 18,
    do_scoreboard_wait_on_first_thread_switch: bool => 19,
    disable_implicit_point_line_varyings: bool => 20,
    no_prim_pack: bool => 21,
    never_defer_fep_depth_writes: bool => 22,
    number_of_varyings_in_fragment_shader: u32 => 24,
    coordinate_shader_output_vpm_segment_size: u32 => 28,
    min_coord_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size: u32 => 32,
    coordinate_shader_input_vpm_segment_size: u32 => 36,
    min_coord_shader_input_segments_required_in_play: u32 => 40,
    vertex_shader_output_vpm_segment_size: u32 => 44,
    min_vertex_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size: u32 => 48,
    vertex_shader_input_vpm_segment_size: u32 => 52,
    min_vertex_shader_input_segments_required_in_play: u32 => 56,
    fragment_shader_code_address: u32 => 60,
    fragment_shader_4_way_threadable: bool => 64,
    fragment_shader_start_in_final_thread_section: bool => 65,
    fragment_shader_propagate_nans: bool => 66,
    fragment_shader_uniforms_address: u32 => 68,
    vertex_shader_code_address: u32 => 72,
    vertex_shader_4_way_threadable: bool => 76,
    vertex_shader_start_in_final_thread_section: bool => 77,
    vertex_shader_propagate_nans: bool => 78,
    vertex_shader_uniforms_address: u32 => 80,
    coordinate_shader_code_address: u32 => 84,
    coordinate_shader_4_way_threadable: bool => 88,
    coordinate_shader_start_in_final_thread_section: bool => 89,
    coordinate_shader_propagate_nans: bool => 90,
    coordinate_shader_uniforms_address: u32 => 92,
);
record!(Attribute, GL_SHADER_STATE_ATTRIBUTE_RECORD, 36,
    address: u32 => 0,
    vec_size: u32 => 4,
    r#type: u32 => 8,
    signed_int_type: bool => 12,
    normalized_int_type: bool => 13,
    read_as_int_uint: bool => 14,
    number_of_values_read_by_coordinate_shader: u32 => 16,
    number_of_values_read_by_vertex_shader: u32 => 20,
    instance_divisor: u32 => 24,
    stride: u32 => 28,
    maximum_index: u32 => 32,
);

/// # Safety
/// The exclusive indirect mapping covers the allocation in state, with
/// one 32-byte shader record followed by one 16-byte record per attribute.
unsafe fn write_records(
    ctx: &Renderer,
    pipeline: &Pipeline,
    layout: &Layout,
    limit: u32,
    state: State,
) {
    let Pipeline {
        coordinate,
        vertex,
        fragment,
    } = pipeline;
    let [cu, vu, fu] = state.uniforms;
    let base = ctx.programs.address;
    // SAFETY: The reservation is aligned and includes every attribute.
    let output = unsafe { ctx.indirect.cpu.add(state.record.start as usize) };
    // On 7.1.10 the old implicit-varying bit would insert a primitive ID,
    // shifting each interpolated color and texture coordinate by one.
    macro_rules! shader {
        ($record:ident) => {
            $record {
                enable_clipping: true,
                fragment_shader_code_address: base.wrapping_add(fragment.offset.into()),
                fragment_shader_uniforms_address: fu,
                fragment_shader_4_way_threadable: fragment.threads == 4,
                fragment_shader_start_in_final_thread_section: fragment.single_segment != 0,
                number_of_varyings_in_fragment_shader: fragment.inputs.into(),
                disable_implicit_point_line_varyings: fragment.implicit_point_line == 0,
                do_scoreboard_wait_on_first_thread_switch: fragment.lock_scoreboard != 0,
                fragment_shader_uses_real_pixel_centre_w_in_addition_to_centroid_w2: fragment
                    .center_w
                    != 0,
                turn_off_early_z_test: fragment.disable_early_z != 0,
                fragment_shader_does_z_writes: fragment.writes_z != 0,
                coordinate_shader_code_address: base.wrapping_add(coordinate.offset.into()),
                coordinate_shader_uniforms_address: cu,
                coordinate_shader_4_way_threadable: coordinate.threads == 4,
                coordinate_shader_start_in_final_thread_section: coordinate.single_segment != 0,
                coordinate_shader_input_vpm_segment_size: coordinate.vpm_in.into(),
                coordinate_shader_output_vpm_segment_size: coordinate.vpm_out.into(),
                min_coord_shader_input_segments_required_in_play: coordinate.input_segments.into(),
                min_coord_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size:
                    coordinate.output_segments.into(),
                vertex_shader_code_address: base.wrapping_add(vertex.offset.into()),
                vertex_shader_uniforms_address: vu,
                vertex_shader_4_way_threadable: vertex.threads == 4,
                vertex_shader_start_in_final_thread_section: vertex.single_segment != 0,
                vertex_shader_input_vpm_segment_size: vertex.vpm_in.into(),
                vertex_shader_output_vpm_segment_size: vertex.vpm_out.into(),
                min_vertex_shader_input_segments_required_in_play: vertex.input_segments.into(),
                min_vertex_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size:
                    vertex.output_segments.into(),
                ..$record::default()
            }
        };
    }
    // SAFETY: Both versions encode 32 bytes before the attributes. Mesa's
    // two generated packers select the bit locations for the chip revision.
    unsafe {
        if ctx.draw_index_record {
            shader!(DrawIndex).pack(output);
        } else {
            shader!(Shader).pack(output);
        }
    }
    for i in 0..usize::from(layout.count) {
        let attribute = Attribute {
            r#type: 2, // ATTRIBUTE_FLOAT
            vec_size: state.vectors[i].into(),
            address: state.attributes[i],
            stride: layout.stride.into(),
            maximum_index: limit,
            number_of_values_read_by_vertex_shader: vertex.attributes[i].into(),
            number_of_values_read_by_coordinate_shader: coordinate.attributes[i].into(),
            ..Attribute::default()
        };
        // SAFETY: The allocation included layout.count 16-byte records.
        unsafe { attribute.pack(output.add(32 + i * 16)) };
    }
}

/// # Safety
/// The selected pipeline specifies the readable constant words. Retain its
/// immutable vertex layout and the exclusive indirect stream until return.
pub(super) unsafe fn shader_state(ctx: &mut Renderer, draw: &Draw) -> Option<u32> {
    let pipeline = pectin_fixed_pipelines.get(draw.pipe as usize)?;
    let mut stream = ctx.indirect_stream();
    let bindings = ctx.bindings(draw.bindings);
    let uniforms = [&pipeline.coordinate, &pipeline.vertex, &pipeline.fragment].map(|program| {
        // SAFETY: Each stage has a distinct generated range. A failed
        // reservation still advances through all remaining stages.
        unsafe { bindings.write(&mut stream, program.uniforms) }
    });
    // SAFETY: The selected draw retains its static quad or mesh layout.
    let layout = unsafe { &*draw.layout };
    let state = stream.state(draw.vertex, layout, uniforms);
    ctx.pass.indirect_bytes = stream.used;
    if !state.record.valid {
        return None;
    }
    let address = state.record.address;
    // SAFETY: The block is valid only after all uniform allocations
    // succeeded and the shader plus its attributes fit in the mapping.
    unsafe { write_records(ctx, pipeline, layout, draw.limit, state) };
    Some(address)
}

/// # Safety
/// Retain the active renderer mappings, vertex layout, selected constant
/// words and any index buffer until command recording is complete.
pub(super) unsafe fn draw(ctx: *mut Renderer, draw: Draw) -> i32 {
    // SAFETY: A supplied renderer has an initialized pass status.
    if ctx.is_null() || !unsafe { (*ctx).pass.active } {
        return 0;
    }
    // SAFETY: The renderer owns both streams during this draw.
    let ctx = unsafe { &mut *ctx };
    let stream = ctx.pass.binning;
    let plan = fixed_draw::Draw {
        used: stream.cursor.addr().wrapping_sub(stream.base.addr()),
        capacity: stream.capacity,
        pipeline: draw.pipe as u32,
        pipelines: pectin_fixed_pipelines.len() as u32,
        count: draw.count,
        index: draw.index,
        index_width: draw.index_width,
        blend: draw.blend,
        cull: draw.cull,
        depth: draw.depth,
        write_depth: draw.write_depth,
    }
    .packets();
    if !plan.valid {
        return 0;
    }
    // SAFETY: The validated pipeline and layout determine all uniforms
    // and reserved records. The binning cursor changes only on success.
    let Some(state) = (unsafe { shader_state(ctx, &draw) }) else {
        return 0;
    };
    // SAFETY: The plan reserved 256 bytes. Every indexed or array sequence
    // fits with optional blending, and the layout stays readable.
    unsafe {
        packets::draw(
            &mut ctx.pass.binning,
            &draw,
            plan,
            state,
            (*draw.layout).count,
        );
    }
    ctx.pass.draws = ctx.pass.draws.wrapping_add(1);
    1
}

/// # Safety
/// Supply the retained renderer and inputs required by draw.
// SAFETY: Sole device draw entry declared by native/fixed_draw.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_draw(ctx: *mut Renderer, request: Draw) -> i32 {
    // SAFETY: The device retains the active renderer and input bindings.
    unsafe { draw(ctx, request) }
}
