//! Indirect lists from Pectin's draw comparison at cbfb63c9, following
//! Mesa 26.3.2 v3dvx_cmd_buffer.c and v3dx_draw.c. See third_party/licenses/mesa.txt.
use super::{Case, Reference, Uniforms};
use crate::mesa_packets::*;

// The two revisions of the shader state packet share these inputs.
macro_rules! shader {
    ($record:ident, $mode:ident, $geometry:ident, $streams:ident) => {
        $record {
            enable_clipping: true,
            fragment_shader_does_z_writes: $mode & 4 != 0,
            turn_off_early_z_test: $mode & 8 != 0,
            fragment_shader_uses_real_pixel_centre_w_in_addition_to_centroid_w2: $mode & 32 != 0,
            any_shader_reads_hardware_written_primitive_id: $mode & 64 != 0
                || ($geometry && $mode & 48 != 0),
            insert_primitive_id_as_first_varying_to_fragment_shader: !$geometry && $mode & 64 != 0,
            do_scoreboard_wait_on_first_thread_switch: $mode & 128 != 0,
            disable_implicit_point_line_varyings: $mode & 256 == 0,
            point_size_in_shaded_vertex_data: if $geometry {
                $mode & 8 != 0
            } else {
                $mode & 256 != 0
            },
            enable_sample_rate_shading: $mode & 14 == 12,
            number_of_varyings_in_fragment_shader: 48,
            coordinate_shader_code_address: 0x30040,
            vertex_shader_code_address: 0x40080,
            fragment_shader_code_address: 0x500c0,
            vertex_shader_input_vpm_segment_size: 1,
            coordinate_shader_output_vpm_segment_size: 2,
            vertex_shader_output_vpm_segment_size: 5,
            coordinate_shader_uniforms_address: $streams[2],
            vertex_shader_uniforms_address: $streams[1],
            fragment_shader_uniforms_address: $streams[0],
            min_coord_shader_input_segments_required_in_play: 2,
            min_vertex_shader_input_segments_required_in_play: 5,
            min_coord_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size: 4,
            min_vertex_shader_output_segments_required_in_play_in_addition_to_vcm_cache_size: 7,
            coordinate_shader_4_way_threadable: true,
            fragment_shader_4_way_threadable: true,
            vertex_shader_start_in_final_thread_section: true,
            fragment_shader_start_in_final_thread_section: true,
            vertex_id_read_by_coordinate_shader: $mode & 4 != 0,
            instance_id_read_by_coordinate_shader: $mode & 8 != 0,
            base_instance_id_read_by_coordinate_shader: $mode & 16 != 0,
            vertex_id_read_by_vertex_shader: $mode & 32 != 0,
            instance_id_read_by_vertex_shader: $mode & 64 != 0,
            base_instance_id_read_by_vertex_shader: $mode & 128 != 0,
            ..$record::default()
        }
        .pack()
    };
}

impl Reference {
    fn texture(&mut self, slot: u32) -> [u32; 2] {
        self.add(40 + slot as usize);
        let address = (41 + slot) * 65536 + 4096;
        let texture = self.indirect.align(32);
        self.indirect.write(
            &TextureShaderState {
                texture_base_pointer: address,
                texture_base_pointer_cr: address >> 6,
                texture_base_pointer_cb: address >> 6,
                chroma_offset_x: 1,
                chroma_offset_y: 1,
                level_0_is_strictly_uif: true,
                extended: true,
                texture_type: 4,
                image_depth: 1,
                image_width: 123 + slot,
                image_height: 100 + slot,
                swizzle_r: 2,
                swizzle_g: 3,
                swizzle_b: 4,
                swizzle_a: 5,
                ..TextureShaderState::default()
            }
            .pack(),
        );
        let sampler = self.indirect.align(32);
        self.indirect.write(
            &SamplerState {
                min_filter_nearest: slot.is_multiple_of(2),
                mag_filter_nearest: slot.is_multiple_of(2),
                mip_filter_nearest: true,
                max_level_of_detail: 15.0,
                wrap_r: 1,
                ..SamplerState::default()
            }
            .pack(),
        );
        [texture, sampler]
    }

    fn uniforms(&mut self, variant: Uniforms, streams: &mut [u32; 5]) -> bool {
        let mut unit_one = [0; 2];
        for slot in 0..variant.textures() {
            let states = self.texture(slot);
            if slot == 1 {
                unit_one = states;
            }
        }
        // The first bad uniform ends the fragment stream immediately. The
        // other four stages run only after that entire stream succeeded.
        let count = match variant {
            Uniforms::Extended => 25,
            Uniforms::Inline | Uniforms::MissingStorage => 24,
            Uniforms::MissingInline | Uniforms::ZeroUnit => 23,
            Uniforms::NoSpill => 21,
            Uniforms::NoTexture => 9,
            Uniforms::Unsupported => 3,
        };
        let words = [
            0x7fc0face,
            12288f32.to_bits(),
            (-6720f32).to_bits(),
            1f32.to_bits(),
            0,
            0.5f32.to_bits(),
            (-1f32).to_bits(),
            0.123456f32.to_bits(),
            256.25f32.to_bits(),
            0x20000 + (unit_one[0] | 5),
            0x20000 + (unit_one[1] | 19),
            124,
            100,
            1,
            1,
            1,
            1,
            0,
            1f32.to_bits(),
            1f32.to_bits(),
            4,
            0x80000,
            1024,
            if variant == Uniforms::Inline {
                0x241434
            } else {
                0x1f1254
            },
            0x200030,
        ];
        for stream in streams {
            *stream = 0x20000 + self.indirect.align(4);
            for (index, word) in words[..count].iter().enumerate() {
                match index {
                    21 => self.add(7),
                    23 => self.add(if variant == Uniforms::Inline { 35 } else { 30 }),
                    24 => self.add(31),
                    _ => (),
                }
                self.indirect.write(&word.to_ne_bytes());
            }
            if self.indirect.failed || !matches!(variant, Uniforms::Inline | Uniforms::Extended) {
                return false;
            }
        }
        true
    }

    fn geometry(&mut self, n: u32, streams: [u32; 5]) {
        self.add(5);
        self.add(6);
        self.indirect.write(
            &GeometryShaderStateRecord {
                geometry_bin_mode_shader_code_address: 0x60000,
                geometry_bin_mode_shader_4_way_threadable: true,
                geometry_bin_mode_shader_uniforms_address: streams[4],
                geometry_render_mode_shader_code_address: 0x70000,
                geometry_render_mode_shader_start_in_final_thread_section: true,
                geometry_render_mode_shader_uniforms_address: streams[3],
                ..GeometryShaderStateRecord::default()
            }
            .pack(),
        );
        self.indirect.write(
            &TessellationGeometryCommonParams {
                tessellation_clockwise: true,
                tessellation_invocations: 1,
                geometry_shader_output_format: [2, 2, 2, 1, 1, 0][(n / 4 % 6) as usize],
                geometry_shader_instances: 5,
                ..TessellationGeometryCommonParams::default()
            }
            .pack(),
        );
        for (simd, depth, vertex_segments) in [(n / 4, 13, 1), (n / 8, 31, 2)] {
            self.indirect.write(
                &TessellationGeometryShaderParams {
                    per_patch_data_column_depth: 1,
                    tcs_output_segment_size_in_sectors: 1,
                    tes_output_segment_size_in_sectors: 1,
                    gs_output_segment_size_in_sectors: depth,
                    gs_output_segment_pack_mode: 3 - simd % 4,
                    tbg_max_patches_per_tcs_batch: 1,
                    tbg_min_tcs_output_segments_required_in_play: 1,
                    tbg_min_per_patch_data_segments_required_in_play: 1,
                    tpg_max_patches_per_tes_batch: 1,
                    tpg_max_tcs_output_segments_per_tes_batch: 1,
                    tpg_min_tes_output_segments_required_in_play: 1,
                    gbg_max_tes_output_vertex_segments_per_gs_batch: vertex_segments,
                    gbg_min_gs_output_segments_required_in_play: 1,
                    ..TessellationGeometryShaderParams::default()
                }
                .pack(),
            );
        }
    }

    fn attributes(&mut self, n: u32) {
        // ATTRIBUTE_* encodings in the mf_attr_type order.
        const TYPES: [u32; 20] = [2, 1, 4, 4, 5, 5, 6, 6, 5, 4, 4, 4, 4, 5, 5, 5, 6, 6, 7, 7];
        let count = n % 17;
        if count == 0 {
            self.indirect.write(
                &GlShaderStateAttributeRecord {
                    address: 0x20000,
                    r#type: 2,
                    vec_size: 1,
                    number_of_values_read_by_coordinate_shader: 1,
                    number_of_values_read_by_vertex_shader: 1,
                    ..GlShaderStateAttributeRecord::default()
                }
                .pack(),
            );
        }
        let mut loaded = false;
        for i in 0..count {
            let slot = (i + n) % 6;
            let (bo, offset, stride) = match slot {
                1..=4 => (8 + slot, 256 * (slot - 1), 28 + slot * 4),
                _ => (8, 32, 128),
            };
            self.add(bo as usize);
            let kind = (i + n) % 20;
            let mut cs_read = if n & 128 != 0 { i % 5 } else { 0 };
            // GFXH-930 / GFXH-1602. Force a read at the first attribute
            // for builtins, or the final attribute if none was loaded.
            if !loaded && cs_read == 0 && ((i == 0 && n & 28 != 0) || i + 1 == count) {
                cs_read = 1;
            }
            loaded |= cs_read != 0;
            self.indirect.write(
                &GlShaderStateAttributeRecord {
                    address: (bo + 1) * 65536 + offset + 8 * i,
                    vec_size: (i + 1) % 4,
                    r#type: TYPES[kind as usize],
                    signed_int_type: matches!(kind, 3 | 5 | 7 | 11 | 12 | 14 | 15 | 17 | 19),
                    read_as_int_uint: matches!(kind, 6..=9 | 11 | 14),
                    normalized_int_type: matches!(kind, 2..=5 | 18 | 19),
                    stride,
                    instance_divisor: 512 * i,
                    maximum_index: 0xffffff,
                    number_of_values_read_by_coordinate_shader: cs_read,
                    number_of_values_read_by_vertex_shader: 4 - i % 4,
                }
                .pack(),
            );
        }
    }

    pub(super) fn records(&mut self, case: Case) -> Option<u32> {
        let n = case.mode();
        let geometry = case.geometry();
        let mut streams = [0; 5];
        if let Case::Uniform(variant) = case {
            if !self.uniforms(variant, &mut streams) {
                return None;
            }
        } else {
            streams.fill(0x20000 + self.indirect.align(4));
        }
        let address = 0x20000 + self.indirect.align(32);
        if geometry {
            self.geometry(n, streams);
        }
        // Mesa emits the fragment, vertex, then coordinate relocations.
        for index in [4, 3, 2] {
            self.add(index);
        }
        let packed = if matches!(case, Case::Packet(m) if m & 1 == 0) {
            shader!(GlShaderStateRecord, n, geometry, streams)
        } else {
            shader!(GlShaderStateRecordDrawIndex, n, geometry, streams)
        };
        self.indirect.write(&packed);
        self.attributes(n);
        match case {
            Case::Packet(_) => self.add(8),
            Case::Uniform(_) => {
                for i in [30, 31, 32, 33, 32, 1] {
                    self.add(i);
                }
            }
            Case::Overflow => {
                for i in 8..=182 {
                    self.add(i);
                }
                self.add(182);
            }
            Case::Reject(_) => unreachable!(),
        }
        Some(address)
    }
}
