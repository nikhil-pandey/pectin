//! Value-only interface from the Metal device. No image storage or objects cross this ABI.
#![allow(
    unsafe_code,
    reason = "native/texture.h declares the three Metal plug-in symbols"
)]

use crate::texture::{Allocation, Block, Image, MAX_LEVELS, MipChain};
use core::mem::{align_of, offset_of, size_of};

const _: () = {
    let word = size_of::<usize>();
    assert!(size_of::<Block>() == 4 * word && align_of::<Block>() == word);
    assert!(offset_of!(Block, width) == 0 && offset_of!(Block, height) == word);
    assert!(offset_of!(Block, bytes) == 2 * word && offset_of!(Block, uif_pitch) == 3 * word);
    assert!(size_of::<Image>() == 2 * word && align_of::<Image>() == word);
    assert!(offset_of!(Image, pitch) == 0 && offset_of!(Image, bytes) == word);
    assert!(size_of::<MipChain>() == (2 + 2 * MAX_LEVELS) * word && align_of::<MipChain>() == word);
    assert!(offset_of!(MipChain, levels) == 0 && offset_of!(MipChain, bytes) == word);
    assert!(offset_of!(MipChain, offsets) == 2 * word);
    assert!(offset_of!(MipChain, pitches) == (2 + MAX_LEVELS) * word);
};

// SAFETY: Sole definition in the plug-in. pixels.h supplies nonzero block dimensions.
// The optional mfrp pitch callback accepts two scalar dimensions and retains nothing.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_image(
    block: Block,
    width: usize,
    height: usize,
    multisample: bool,
) -> Image {
    block.image(width, height, multisample)
}

// SAFETY: Same block contract as pectin_metal_image. The caller owns the returned arrays.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_mip_chain(
    block: Block,
    base: Image,
    width: usize,
    height: usize,
    depth: usize,
    images: usize,
    requested: usize,
) -> MipChain {
    block.mip_chain(base, width, height, depth, images, requested)
}

// SAFETY: Unique plug-in symbol declared in native/texture.h. Scalar inputs only.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_prefers_gpu(
    width: usize,
    height: usize,
    format: usize,
    bytes: usize,
    images: usize,
    levels: usize,
    window_server: bool,
    target: bool,
) -> bool {
    Allocation {
        width,
        height,
        format,
        bytes,
        images,
        levels,
    }
    .prefers_gpu(window_server, target)
}
