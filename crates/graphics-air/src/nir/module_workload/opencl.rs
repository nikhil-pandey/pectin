//! Apple's OpenCL reserves buffers for global range and image metadata before kernel arguments.
#![forbid(unsafe_code)]

use super::{Shader, Varyings};
use crate::nir::texture::Op;

// MF_AIR_CL_* in air2nir.h, checked against the native header by air_entry_abi.c.
const RANGE: u64 = 0;
const IMAGES: u64 = 2;
const ARGUMENTS: u64 = 3;

pub(super) fn check(bc: &[u8]) -> i32 {
    let mut varyings = Varyings::default();
    let Some(mut shader) = Shader::translate(bc, "__entry_words", true, &mut varyings) else {
        return 1;
    };
    shader.simplify();
    if !check_buffers(&shader) {
        return 1;
    }
    drop(shader);
    let Some(shader) = Shader::translate(bc, "lod", false, &mut varyings) else {
        return 1;
    };
    let queries = shader
        .textures()
        .filter(|t| t.op() == Op::Lod as u32)
        .count();
    if queries != 1 {
        std::eprintln!("FAIL lod expected one level query, got {queries}");
        return 1;
    }
    std::println!(
        "PASS OpenCL kernels read the buffers of Apple's OpenCL, and a shader can ask for its level"
    );
    0
}

fn check_buffers(shader: &Shader) -> bool {
    let expected = [(RANGE, 4), (RANGE, 12), (IMAGES, 4), (ARGUMENTS + 1, 0)];
    let Ok(stores) = shader.stores(expected.len()) else {
        std::eprintln!("FAIL __entry_words too many stores");
        return false;
    };
    for store in &stores {
        let Some([slot, dest, buffer, source, component]) = store.buffer_access() else {
            std::eprintln!(
                "FAIL __entry_words expected a UBO or SSBO load with constant addresses"
            );
            return false;
        };
        if slot != ARGUMENTS {
            std::eprintln!("FAIL __entry_words stored to buffer {slot}, expected {ARGUMENTS}");
            return false;
        }
        let word = (dest / 4) as u32 as usize;
        let actual = (buffer, source.wrapping_add(4 * component));
        if expected.get(word) != Some(&actual) {
            std::eprintln!(
                "FAIL __entry_words word {word} loaded from {actual:?}, expected {:?}",
                expected.get(word)
            );
            return false;
        }
    }
    if stores.len() != expected.len() {
        std::eprintln!(
            "FAIL __entry_words expected four stores, got {}",
            stores.len()
        );
        return false;
    }
    true
}
