//! Independent shader references translated from the original Mesa builders.
//! Use the primitive NIR operations only, never the compositor's emitters.
#![forbid(unsafe_code)]

use super::{Binding, Builder};

// graphics/compositor/mfws.c at 63519a1, via tests/graphics/shader_reference.inc.
// Attribute 0 holds NDC xy, attribute 1 holds both UV pairs and attribute 2 holds color.
pub(super) fn vertex(b: Builder<'_>) {
    let pos = b.reference_io(Binding::Attribute0, true, 2, c"pos");
    let uv = b.reference_io(Binding::Attribute1, true, 4, c"uv");
    let col = b.reference_io(Binding::Attribute2, true, 4, c"col");
    let position = b.reference_io(Binding::Position, false, 4, c"position");
    let v_uv = b.reference_io(Binding::Varying0, false, 4, c"v_uv");
    let v_col = b.reference_io(Binding::Varying1, false, 4, c"v_col");
    let p = b.load(pos);
    b.store(
        position,
        b.vec4(
            b.channel(p, 0),
            b.channel(p, 1),
            b.imm_float(0.0),
            b.imm_float(1.0),
        ),
    );
    b.store(v_uv, b.load(uv));
    b.store(v_col, b.load(col));
}
