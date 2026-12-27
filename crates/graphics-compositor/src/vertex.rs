//! Vertex inputs and varyings shared by the compositor pipelines.
#![forbid(unsafe_code)]

use crate::color_nir::{Builder, VariableKind};

// NDC xy, two pairs of texture coordinates and the vertex color.
pub(crate) const COMPONENTS: [u8; 3] = [2, 4, 4];

impl Builder<'_> {
    pub(crate) fn build_vertex(self) {
        let b = self;
        let attribute = |slot: usize, name| {
            let kind = match COMPONENTS[slot] {
                2 => VariableKind::Attribute2,
                4 => VariableKind::Attribute4,
                _ => unreachable!(),
            };
            b.variable(kind, slot as u32, name)
        };
        let position = attribute(0, c"pos");
        let uv = attribute(1, c"uv");
        let color = attribute(2, c"col");
        let clip = b.variable(VariableKind::Position, 0, c"position");
        let uv_out = b.variable(VariableKind::VertexVarying, 0, c"v_uv");
        let color_out = b.variable(VariableKind::VertexVarying, 1, c"v_col");
        let xy = b.load(position);
        let p = b.vec4(
            b.channel(xy, 0),
            b.channel(xy, 1),
            b.imm_float(0.0),
            b.imm_float(1.0),
        );
        b.store(clip, p);
        b.store(uv_out, b.load(uv));
        b.store(color_out, b.load(color));
    }
}
