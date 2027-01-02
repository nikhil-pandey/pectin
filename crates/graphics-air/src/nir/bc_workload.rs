//! Real Mesa comparison from tests/graphics/test_bc_nir.c.
use super::fixture::{Shader, with_glsl};
use super::{LocalType, interface::Variable};
use crate::{bc, bc_reference};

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
    // FRAG_RESULT_DATA0 is checked against the Mesa headers.
    let color = b.output_variable(
        Variable {
            name: Some(c"color"),
            kind: LocalType::Float,
            width: 4,
            location: 4,
        },
        false,
        false,
        false,
    );
    b.store(color, rgba);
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
