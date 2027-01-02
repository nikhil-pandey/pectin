//! Compare both the resolution order of the LLVM operands and the raw
//! Mesa serialization of the graph produced by each AIR call.
use super::{Builder, Def, texture::Texel};
use crate::llvm::{Value, ir::wide_shape};

mod arithmetic;
mod imageblock;
mod simd;
mod texture;
pub(crate) use arithmetic::compare as compare_arithmetic;
pub(crate) use imageblock::compare as compare_imageblock;
pub(crate) use simd::compare as compare_simd;
pub(crate) use texture::compare as compare_texture;

fn undef<'a>(b: Builder<'a>, value: Value<'_>) -> Def<'a> {
    let (ok, width, bits, _) = wide_shape(value);
    assert!(ok);
    b.input_undef(width, bits)
}

fn result_bits(value: Value<'_>) -> u32 {
    let (ok, _, bits, _) = wide_shape(value);
    if ok { bits } else { 32 }
}

// The adapter checks the pipe_format and sampler dimension values against
// Mesa and expands nir_image_store with the five supplied source definitions.
fn image_store<'a>(
    b: Builder<'a>,
    src: [Def<'a>; 5],
    slot: u32,
    dim: u32,
    array: bool,
    format: u32,
    kind: Texel,
) {
    unsafe extern "C" {
        fn pectin_test_image_store<'a>(
            b: Builder<'a>,
            src: *const Def<'a>,
            slot: u32,
            dim: u32,
            array: bool,
            format: u32,
            kind: Texel,
        );
    }
    // SAFETY: All five sources come from this builder. Mesa copies them
    // into a single instruction and does not retain the source array.
    unsafe { pectin_test_image_store(b, src.as_ptr(), slot, dim, array, format, kind) };
}

// AIR call errors use an optional, byte-limited callee substitution.
fn diagnostic(template: &[u8], name: &[u8]) -> std::vec::Vec<u8> {
    let Some(at) = template.iter().position(|&b| b == b'%') else {
        return template.to_vec();
    };
    let (prefix, tail) = template.split_at(at);
    if let Some(suffix) = tail.strip_prefix(b"%.60s") {
        [prefix, &name[..name.len().min(60)], suffix].concat()
    } else {
        [prefix, name, tail.strip_prefix(b"%s").unwrap()].concat()
    }
}
