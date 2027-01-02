//! Command list input records from test_v3d71_cl.c at 80058580.
use super::{Blend, Buffer, Draw, RenderPipeline, Surface, Target, VertexBuffer};

impl Target {
    pub(crate) fn all_channels() -> Self {
        Self {
            blend: false,
            factors: Blend::default(),
            write_mask: 15,
        }
    }
}

impl Draw {
    pub(crate) fn quad(
        pipe: &RenderPipeline,
        vb: *mut Buffer,
        texture: &Surface,
        [w, h]: [u32; 2],
    ) -> Self {
        let mut draw = Self {
            pipeline: pipe,
            vb: VertexBuffer {
                bo: vb,
                offset: 0,
                stride: 16,
            },
            vertex_count: 6,
            num_textures: 1,
            vp_w: w as f32,
            vp_h: h as f32,
            ..Self::default()
        };
        draw.attr_offsets[1] = 8;
        draw.textures[0].surface = texture;
        draw.textures[0].linear_filter = true;
        draw.textures[0].clamp_to_edge = true;
        draw
    }

    pub(crate) fn instances(&mut self, count: u32) {
        self.instance_count = count;
    }

    pub(crate) fn lines(&mut self) {
        self.prim_type = 3;
    }

    pub(crate) fn points(&mut self) {
        self.prim_type = 5;
    }

    pub(crate) fn depth_bias(&mut self) {
        self.depth_enable = true;
        self.depth_func = 1;
        self.depth_bias_enable = true;
        self.depth_bias_units = 75497.0;
        self.depth_bias_factor = 2.0;
        self.depth_bias_limit = 0.0045;
    }
}
