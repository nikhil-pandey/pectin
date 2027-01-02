//! Texture reads through the translator, both with and without a read sampler.
#![forbid(unsafe_code)]

use super::{Input, Shader, Varyings};
use std::format;

pub(super) fn check(bc: &[u8]) -> i32 {
    let reads = [
        ("2d", 2, Input::Lod),
        ("2d_i16", 2, Input::Lod),
        ("2d_array", 3, Input::Lod),
        ("3d", 3, Input::Lod),
        ("cube", 3, Input::Lod),
        ("2d_ms", 2, Input::Sample),
        ("depth", 2, Input::Lod),
    ];
    for (kind, count, level) in reads {
        for mode in ["sampler", "plain"] {
            let name = format!("read_{kind}_{mode}");
            let Some(mut shader) = Shader::translate(bc, &name, false, &mut Varyings::default())
            else {
                return 1;
            };
            while shader.fold() {}
            let mut textures = 0;
            for t in shader.textures() {
                if !t.source_is(Input::Coord, &[5, 9, 3][..count]) {
                    std::eprintln!("FAIL {name} texture coordinate or layer");
                    return 1;
                }
                if !t.source_is(level, &[2]) {
                    std::eprintln!("FAIL {name} texture level or multisample index");
                    return 1;
                }
                textures += 1;
            }
            if textures != 1 {
                std::eprintln!("FAIL {name} expected one texture read, got {textures}");
                return 1;
            }
        }
    }
    std::println!(
        "PASS texture reads with and without a read sampler use the coordinate, layer and level given"
    );
    0
}
