//! Draw descriptors from Pectin's draw_parity.c at cbfb63c9.
use super::{Blend, Buffer, Draw, StencilFace, Target, VertexBuffer};

pub(crate) fn targets() -> [Target; 8] {
    core::array::from_fn(|i| {
        let i = i as u8;
        Target {
            blend: !i.is_multiple_of(3),
            factors: Blend {
                src_rgb: i,
                dst_rgb: 8 + i,
                mode_rgb: i % 5,
                src_a: 1 + i,
                dst_a: i,
                mode_a: i % 4,
            },
            write_mask: 15 - i,
        }
    })
}

impl Draw {
    pub(crate) fn bind_textures(&mut self, surfaces: &[super::Surface; 24]) {
        self.num_textures = 24;
        for (i, surface) in surfaces.iter().enumerate() {
            self.textures[i].surface = surface;
            self.textures[i].linear_filter = i % 2 != 0;
        }
    }

    pub(crate) fn reset_input() -> Self {
        Self {
            first_vertex: 33,
            vertex_count: 171,
            vp_x: 12.25,
            vp_y: -155.125,
            vp_w: 384.0,
            vp_h: 210.0,
            blend_color: [0.5, -1.0, 0.123456, 256.25],
            ..Self::default()
        }
    }

    pub(crate) fn packet_input(n: u32, bos: &[*mut Buffer; 210], targets: &[Target; 8]) -> Self {
        let mut draw = Self::reset_input();
        draw.prim_type = ((n / 4) % 6) as u8;
        draw.vb = VertexBuffer {
            bo: bos[8],
            offset: 32,
            stride: 128,
        };
        draw.extra_vbs = core::array::from_fn(|i| VertexBuffer {
            bo: bos[9 + i],
            offset: 256 * i as u32,
            stride: 32 + 4 * i as u32,
        });
        for i in 0..(n % 17) as usize {
            draw.attr_offsets[i] = 8 * i as u32;
            draw.attr_type[i] = ((i as u32 + n) % 20) as u8;
            draw.attr_divisor[i] = 512 * i as u32;
            draw.attr_vb[i] = ((i as u32 + n) % 6) as u8;
        }
        if n & 8 != 0 {
            draw.rt = targets.as_ptr();
        }
        draw.has_blend_color = n & 16 != 0;
        draw.blend_custom = n & 32 != 0;
        draw.factors.mode_rgb = 3;
        draw.factors.src_a = 8;
        draw.write_disable = 7;
        draw.stencil_enable = n & 4 != 0;
        draw.stencil_two_sided = n & 32 != 0;
        draw.stencil_front = StencilFace {
            func: 1,
            fail_op: 2,
            depth_fail_op: 6,
            pass_op: 4,
            compare_mask: 0xaa,
            write_mask: 0x55,
            reference: 0xff,
        };
        draw.stencil_back = StencilFace {
            func: 7,
            fail_op: 6,
            depth_fail_op: 3,
            pass_op: 5,
            compare_mask: 0x3c,
            write_mask: 0xc3,
            reference: 0x12,
        };
        draw.depth_enable = n & 16 != 0;
        draw.depth_write = n & 32 != 0;
        draw.depth_func = ((n >> 6) & 7) as u8;
        draw.depth_bias_enable = n & 64 != 0;
        draw.depth_bias_factor = -2.75;
        draw.depth_bias_units = 0.125;
        draw.depth_bias_limit = 12.5;
        draw.depth_bounds_enable = n & 128 != 0;
        draw.depth_bounds_min = 0.15;
        draw.depth_bounds_max = 0.7;
        draw.depth_clamp = n & 8 != 0;
        draw.has_sample_mask = n & 4 != 0;
        draw.sample_mask = 0xb;
        draw.sample_coverage = 0.314159;
        draw.cull_mode = (n % 3) as u8;
        draw.front_ccw = n & 8 != 0;
        draw.provoking_first = n & 4 != 0;
        draw.wireframe = n & 16 != 0;
        draw.wirepoints = n & 32 != 0;
        draw.opengl_depth = n & 64 != 0;
        draw.line_width = if n & 4 != 0 { 2.25 } else { -1.0 };
        draw.point_size = if n & 8 != 0 { 1.5 } else { 0.0 };
        if n & 128 != 0 {
            draw.vp_zmin = 0.875;
            draw.vp_zmax = 0.125;
            draw.vp_x = -(n as f32) - 0.123;
            draw.vp_h = -128.0;
        }
        draw.has_scissor = n & 8 != 0;
        draw.sc_x0 = 31;
        draw.sc_x1 = 221;
        draw.sc_y1 = 190;
        if n & 16 != 0 {
            draw.index_bo = bos[13];
        }
        draw.index_type = (n % 3) as u8;
        draw.index_offset = 64;
        draw.index_buffer_size = if n & 32 != 0 { 513 } else { 0 };
        draw.primitive_restart = n & 64 != 0;
        draw.base_vertex = if n & 4 != 0 { -7 } else { 0 };
        draw.instance_count = if n & 8 != 0 { 29 } else { 0 };
        draw.first_instance = if n & 128 != 0 { 4 } else { 0 };
        if n & 32 != 0 {
            draw.counter_bo = bos[14];
        }
        draw.counter_offset = 256;
        draw
    }

    pub(crate) fn next_packet(&mut self) {
        self.counter_bo = core::ptr::null_mut();
        self.vp_y = 500.0;
        self.has_scissor = false;
    }
}
