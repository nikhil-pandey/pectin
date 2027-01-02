//! Real Mesa comparison from tests/graphics/test_bc_nir.c.
use super::fixture::{Shader, with_glsl};
use super::{Builder, Def};
use crate::{bc, bc_reference};

unsafe extern "C" {
    fn pectin_test_color<'a>(builder: Builder<'a>, rgba: Def<'a>);
}

fn build(kind: u32, signed: bool, texel: i32, reference: bool) -> Shader {
    let mut shader = Shader::fragment(c"block", false);
    let b = shader.builder();
    // The old fixture emits all four immediates even for a two-word block.
    let words = [0, 1, 2, 3].map(|i| b.imm_int((0xa960_314f_u32 + i * 0x20_0601) as i32));
    let block = b.vector(&words[..if matches!(kind, 1 | 4) { 2 } else { 4 }]);
    let x = b.imm_int(texel % 4);
    let y = b.imm_int(texel / 4);
    let rgba = if reference {
        bc_reference::reference(b, kind, signed, block, x, y)
    } else {
        bc::texel(b, kind, signed, block, x, y)
    };
    // SAFETY: Both decoders produce four 32-bit channels in this fragment
    // shader. The native adapter stores them to FRAG_RESULT_DATA0.
    unsafe { pectin_test_color(b, rgba) };
    shader
}

// SAFETY: The runner links only this entry point into the BC executable.
#[unsafe(export_name = "main")]
extern "C" fn run() -> i32 {
    with_glsl(|| {
        let mut cases = 0;
        for kind in 1..=5 {
            for sign in 0..=u32::from(kind >= 4) {
                for texel in 0..16 {
                    let mut reference = build(kind, sign != 0, texel, true);
                    let expected = reference.serialize(Some(c"BC texel"));
                    let mut shader = build(kind, sign != 0, texel, false);
                    let actual = shader.serialize(Some(c"BC texel"));
                    if expected.is_none() || expected != actual {
                        std::eprintln!("BC{kind} signed={sign} texel={texel} NIR mismatch");
                        return 1;
                    }
                    cases += 1;
                }
            }
        }
        std::println!("PASS {cases} BC texel NIR comparisons");
        0
    })
}
