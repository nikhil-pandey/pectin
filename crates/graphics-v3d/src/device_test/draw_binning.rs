//! Expected V3D 7.1 binning commands from Pectin at cbfb63c9 and Mesa 26.3.2
//! v3dvx_cmd_buffer.c and v3dx_emit.c. See third_party/licenses/mesa.txt.
use super::{Case, Reference};
use crate::mesa_packets::*;

impl Reference {
    fn config(&mut self, n: u32) {
        let msaa = n & 6 == 4;
        self.bcl.write(
            &CfgBits {
                enable_forward_facing_primitive: n % 3 != 1,
                enable_reverse_facing_primitive: n % 3 != 2,
                clockwise_primitives: n & 8 != 0,
                direct3d_provoking_vertex: n & 4 != 0,
                direct3d_wireframe_triangles_mode: n & 16 != 0,
                direct3d_point_fill_mode: n & 32 != 0,
                z_clipping_mode: if n & 64 != 0 { 1 } else { 2 },
                z_clamp_mode: n & 8 != 0,
                enable_depth_offset: n & 64 != 0,
                depth_test_function: if n & 16 != 0 { n >> 6 } else { 7 },
                z_updates_enable: n & 48 == 48,
                depth_bounds_test_enable: n & 128 != 0,
                stencil_enable: n & 4 != 0,
                rasterizer_oversample_mode: u32::from(msaa),
                line_rasterization: u32::from(msaa),
                blend_enable: n & 24 != 0,
                ..CfgBits::default()
            }
            .pack(),
        );
        if n & 4 != 0 {
            self.bcl.write(
                &StencilCfg {
                    front_config: true,
                    back_config: n & 32 == 0,
                    stencil_test_function: 1,
                    stencil_test_fail_op: 2,
                    depth_test_fail_op: 6,
                    stencil_pass_op: 4,
                    stencil_test_mask: 0xaa,
                    stencil_write_mask: 0x55,
                    stencil_ref_value: 0xff,
                    ..StencilCfg::default()
                }
                .pack(),
            );
            if n & 32 != 0 {
                self.bcl.write(
                    &StencilCfg {
                        back_config: true,
                        stencil_test_function: 7,
                        stencil_test_fail_op: 6,
                        depth_test_fail_op: 3,
                        stencil_pass_op: 5,
                        stencil_test_mask: 0x3c,
                        stencil_write_mask: 0xc3,
                        stencil_ref_value: 0x12,
                        ..StencilCfg::default()
                    }
                    .pack(),
                );
            }
        }
    }

    fn blend(&mut self, case: Case) {
        let n = case.mode();
        if n & 8 != 0 {
            self.bcl.write(
                &ColorWriteMasks {
                    mask: 0x76543210,
                    ..ColorWriteMasks::default()
                }
                .pack(),
            );
            self.bcl.write(
                &BlendEnables {
                    mask: 0xb6,
                    ..BlendEnables::default()
                }
                .pack(),
            );
            for i in [1, 2, 4, 5, 7] {
                self.bcl.write(
                    &BlendCfg {
                        render_target_mask: 1 << i,
                        color_blend_mode: i % 5,
                        color_blend_src_factor: i,
                        color_blend_dst_factor: 8 + i,
                        alpha_blend_mode: i % 4,
                        alpha_blend_src_factor: 1 + i,
                        alpha_blend_dst_factor: i,
                        ..BlendCfg::default()
                    }
                    .pack(),
                );
            }
            if n & 16 != 0 {
                // Binary16 encodings of [0.5, -1.0, 0.123456, 256.25].
                self.bcl.write(
                    &BlendConstantColor {
                        red_f16: 0x3800,
                        green_f16: 0xbc00,
                        blue_f16: 0x2fe7,
                        alpha_f16: 0x5c01,
                        ..BlendConstantColor::default()
                    }
                    .pack(),
                );
            }
        } else {
            let mask = if matches!(case, Case::Packet(_)) {
                7
            } else {
                0
            };
            self.bcl.write(
                &ColorWriteMasks {
                    mask,
                    ..ColorWriteMasks::default()
                }
                .pack(),
            );
            self.bcl.write(
                &BlendEnables {
                    mask: (n >> 4) & 1,
                    ..BlendEnables::default()
                }
                .pack(),
            );
            if n & 16 != 0 {
                let custom = n & 32 != 0;
                self.bcl.write(
                    &BlendCfg {
                        render_target_mask: 1,
                        color_blend_mode: if custom { 3 } else { 0 },
                        color_blend_src_factor: u32::from(!custom),
                        color_blend_dst_factor: if custom { 0 } else { 7 },
                        alpha_blend_src_factor: if custom { 8 } else { 1 },
                        alpha_blend_dst_factor: if custom { 0 } else { 7 },
                        ..BlendCfg::default()
                    }
                    .pack(),
                );
            }
        }
    }

    fn samples(&mut self, n: u32) {
        if n & 32 != 0 {
            // The second draw disables the counter set by the first one.
            self.add(14);
            self.counted = true;
            self.counting = self.draws == 0;
            self.bcl.write(
                &OcclusionQueryCounter {
                    address: if self.counting { 0xf0100 } else { 0 },
                    ..OcclusionQueryCounter::default()
                }
                .pack(),
            );
        }
        self.bcl.write(
            &SampleState {
                coverage: if n & 4 != 0 { 0.314159 } else { 1.0 },
                mask: if n & 4 != 0 { 11 } else { 15 },
                ..SampleState::default()
            }
            .pack(),
        );
        if n & 128 != 0 {
            self.bcl.write(
                &DepthBoundsTestLimits {
                    lower_test_limit: 0.15,
                    upper_test_limit: 0.7,
                    ..DepthBoundsTestLimits::default()
                }
                .pack(),
            );
        }
        let bias = if n & 64 != 0 {
            DepthOffset {
                depth_offset_factor: -2.75,
                depth_offset_units: 0.125,
                limit: 12.5,
                ..DepthOffset::default()
            }
        } else {
            DepthOffset::default()
        };
        self.bcl.write(&bias.pack());
        if n & 16 != 0 {
            self.bcl.write(
                &FlatShadeFlags {
                    varying_offset_v0: 1,
                    flat_shade_flags_for_varyings_v024: 0x123456,
                    action_for_flat_shade_flags_of_lower_numbered_varyings: 1,
                    action_for_flat_shade_flags_of_higher_numbered_varyings: 1,
                    ..FlatShadeFlags::default()
                }
                .pack(),
            );
            self.bcl.write(
                &FlatShadeFlags {
                    varying_offset_v0: 2,
                    flat_shade_flags_for_varyings_v024: 0x9876,
                    ..FlatShadeFlags::default()
                }
                .pack(),
            );
            self.bcl.write(
                &NonPerspectiveFlags {
                    non_perspective_flags_for_varyings_v024: 0xabcdef,
                    action_for_non_perspective_flags_of_higher_numbered_varyings: 1,
                    ..NonPerspectiveFlags::default()
                }
                .pack(),
            );
            self.bcl.write(
                &CentroidFlags {
                    varying_offset_v0: 2,
                    centroid_flags_for_varyings_v024: 0x5aa5,
                    action_for_centroid_flags_of_lower_numbered_varyings: 1,
                    action_for_centroid_flags_of_higher_numbered_varyings: 1,
                    ..CentroidFlags::default()
                }
                .pack(),
            );
        } else {
            self.bcl.write(&ZeroAllFlatShadeFlags::default().pack());
            self.bcl
                .write(&ZeroAllNonPerspectiveFlags::default().pack());
            self.bcl.write(&ZeroAllCentroidFlags::default().pack());
        }
    }

    fn viewport(&mut self, n: u32) {
        let reversed = n & 128 != 0;
        let second = self.draws != 0;
        let (mut left, mut right) = if reversed {
            (0, 383_u32.saturating_sub(n))
        } else {
            (12, 396)
        };
        let (bottom, top) = match (reversed, second) {
            (true, false) => (0, 0),
            (true, true) => (372, 500),
            (false, false) => (0, 54),
            (false, true) => (500, 710),
        };
        if !second && n & 8 != 0 {
            left = 31;
            right = right.min(221);
        }
        let width = right.saturating_sub(left);
        if width != 0 && bottom < top {
            let [x0, y0, x1, y1] = self.bounds;
            self.bounds = if x1 > x0 && y1 > y0 {
                [x0.min(left), y0.min(bottom), x1.max(right), y1.max(top)]
            } else {
                [left, bottom, right, top]
            };
        }
        self.bcl.write(
            &ClipWindow {
                clip_window_left_pixel_coordinate: left,
                clip_window_bottom_pixel_coordinate: bottom,
                clip_window_width_in_pixels: width,
                clip_window_height_in_pixels: top - bottom,
                ..ClipWindow::default()
            }
            .pack(),
        );
        self.bcl.write(
            &ClipperXyScaling {
                viewport_half_width_in_1_64th_of_pixel: 12288.0,
                viewport_half_height_in_1_64th_of_pixel: if reversed { 4096.0 } else { -6720.0 },
                ..ClipperXyScaling::default()
            }
            .pack(),
        );
        self.bcl.write(
            &ClipperZScaleAndOffset {
                viewport_z_offset_zc_to_zs: if reversed { 0.875 } else { 0.0 },
                viewport_z_scale_zc_to_zs: if reversed { -0.75 } else { 1.0 },
                ..ClipperZScaleAndOffset::default()
            }
            .pack(),
        );
        let (minimum_zw, maximum_zw) = match (reversed, n & 64 != 0) {
            (false, false) => (0.0, 1.0),
            (false, true) => (-1.0, 1.0),
            (true, false) => (0.125, 0.875),
            (true, true) => (0.125, 1.625),
        };
        self.bcl.write(
            &ClipperZMinMaxClippingPlanes {
                minimum_zw,
                maximum_zw,
                ..ClipperZMinMaxClippingPlanes::default()
            }
            .pack(),
        );
        let split = |mut fine: f32| {
            let mut coarse = 0;
            while fine < 0.0 {
                fine += 64.0;
                coarse -= 1;
            }
            (coarse, fine)
        };
        let (coarse_x, fine_x) = split(if reversed {
            -(n as f32) - 0.123 + 192.0
        } else {
            204.25
        });
        let (coarse_y, fine_y) = split(match (reversed, second) {
            (false, false) => -50.125,
            (false, true) => 605.0,
            (true, false) => -219.125,
            (true, true) => 436.0,
        });
        self.bcl.write(
            &ViewportOffset {
                coarse_x,
                fine_x,
                coarse_y,
                fine_y,
                ..ViewportOffset::default()
            }
            .pack(),
        );
        self.bcl.write(
            &PointSize {
                point_size: if n & 8 != 0 { 1.5 } else { 1.0 },
                ..PointSize::default()
            }
            .pack(),
        );
        self.bcl.write(
            &LineWidth {
                line_width: if n & 4 != 0 { 2.25 } else { 1.0 },
                ..LineWidth::default()
            }
            .pack(),
        );
    }

    pub(super) fn binning(&mut self, case: Case, address: u32) {
        let n = case.mode();
        self.config(n);
        self.blend(case);
        self.samples(n);
        self.viewport(n);
        self.bcl.write(
            &VcmCacheSize {
                number_of_16_vertex_batches_for_binning: 3,
                number_of_16_vertex_batches_for_rendering: 6,
                ..VcmCacheSize::default()
            }
            .pack(),
        );
        let number_of_attribute_arrays = (n % 17).max(1);
        if case.geometry() {
            self.bcl.write(
                &GlShaderStateIncludingGs {
                    address,
                    number_of_attribute_arrays,
                    ..GlShaderStateIncludingGs::default()
                }
                .pack(),
            );
        } else {
            self.bcl.write(
                &GlShaderState {
                    address,
                    number_of_attribute_arrays,
                    ..GlShaderState::default()
                }
                .pack(),
            );
        }
        if n & 132 != 0 {
            self.bcl.write(
                &BaseVertexBaseInstance {
                    base_vertex: if n & 4 != 0 { (-7i32) as u32 } else { 0 },
                    base_instance: if n & 128 != 0 { 4 } else { 0 },
                    ..BaseVertexBaseInstance::default()
                }
                .pack(),
            );
        }
        let mode = [4, 5, 6, 1, 3, 0][(n / 4 % 6) as usize];
        if n & 16 != 0 {
            self.add(13);
            self.bcl.write(
                &IndexBufferSetup {
                    address: 0xe0040,
                    size: if n & 32 != 0 { 513 } else { 65472 },
                    ..IndexBufferSetup::default()
                }
                .pack(),
            );
            let (index_type, index_offset) = [(1, 66), (2, 132), (0, 33)][n as usize % 3];
            let enable_primitive_restarts = n & 64 != 0;
            if n & 8 != 0 {
                self.bcl.write(
                    &IndexedInstancedPrimList {
                        mode,
                        index_type,
                        index_offset,
                        enable_primitive_restarts,
                        instance_length: 171,
                        number_of_instances: 29,
                        ..IndexedInstancedPrimList::default()
                    }
                    .pack(),
                );
            } else {
                self.bcl.write(
                    &IndexedPrimList {
                        mode,
                        index_type,
                        index_offset,
                        enable_primitive_restarts,
                        length: 171,
                        ..IndexedPrimList::default()
                    }
                    .pack(),
                );
            }
        } else if n & 8 != 0 {
            self.bcl.write(
                &VertexArrayInstancedPrims {
                    mode,
                    index_of_first_vertex: 33,
                    instance_length: 171,
                    number_of_instances: 29,
                    ..VertexArrayInstancedPrims::default()
                }
                .pack(),
            );
        } else {
            self.bcl.write(
                &VertexArrayPrims {
                    mode,
                    index_of_first_vertex: 33,
                    length: 171,
                    ..VertexArrayPrims::default()
                }
                .pack(),
            );
        }
        self.draws += 1;
    }
}
