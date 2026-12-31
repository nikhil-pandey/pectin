//! Value-only interface from the Metal device. No image storage or objects cross this ABI.
#![allow(
    unsafe_code,
    reason = "native/texture.h declares the Metal plug-in symbols"
)]

use crate::capabilities::TEXTURE_LIMITS;
use crate::descriptor::{self, Check, Descriptor, Limits, SizeCheck};
use crate::texture::iosurface::{Extent, Plane, Second, Ycc};
use crate::texture::{Allocation, Block, Image, MAX_LEVELS, MipChain};
use crate::view::{Parent, Request, Root, View};
use core::ffi::{CStr, c_char};
use core::mem::{align_of, offset_of, size_of};

#[repr(C)]
#[derive(Default)]
struct SecondImage {
    bytes: usize,
    chroma: Extent,
    valid: bool,
}

const _: () = {
    let word = size_of::<usize>();
    assert!(size_of::<Block>() == 4 * word && align_of::<Block>() == word);
    assert!(offset_of!(Block, width) == 0 && offset_of!(Block, height) == word);
    assert!(offset_of!(Block, bytes) == 2 * word && offset_of!(Block, format) == 3 * word);
    assert!(size_of::<Image>() == 2 * word && align_of::<Image>() == word);
    assert!(offset_of!(Image, pitch) == 0 && offset_of!(Image, bytes) == word);
    assert!(size_of::<MipChain>() == (2 + 2 * MAX_LEVELS) * word && align_of::<MipChain>() == word);
    assert!(offset_of!(MipChain, levels) == 0 && offset_of!(MipChain, bytes) == word);
    assert!(offset_of!(MipChain, offsets) == 2 * word);
    assert!(offset_of!(MipChain, pitches) == (2 + MAX_LEVELS) * word);
    assert!(size_of::<Plane>() == 24 && align_of::<Plane>() == 8);
    assert!(offset_of!(Plane, width) == 0 && offset_of!(Plane, height) == 8);
    assert!(offset_of!(Plane, pitch) == 16);
    assert!(size_of::<Extent>() == 16 && align_of::<Extent>() == 8);
    assert!(offset_of!(Extent, width) == 0 && offset_of!(Extent, height) == 8);
    assert!(size_of::<Second>() == 1);
    assert!(size_of::<SecondImage>() == 32 && align_of::<SecondImage>() == 8);
    assert!(offset_of!(SecondImage, bytes) == 0 && offset_of!(SecondImage, chroma) == 8);
    assert!(offset_of!(SecondImage, valid) == 24);
    assert!(size_of::<Ycc>() == 12 && align_of::<Ycc>() == 4);
    assert!(offset_of!(Ycc, kr) == 0 && offset_of!(Ycc, kb) == 4);
    assert!(offset_of!(Ycc, order) == 8 && offset_of!(Ycc, raw) == 9);
    assert!(offset_of!(Ycc, full) == 10 && offset_of!(Ycc, unknown_matrix) == 11);
};

// SAFETY: Unique native/texture.h entry with copied pixel format codes.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_ycc_format(format: usize, surface_format: u32) -> Ycc {
    Ycc::describe(format, surface_format)
}

/// # Safety
/// A non-null name must be a readable, immutable C string for this call.
// SAFETY: Unique native/texture.h entry. The device retains the string owner.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_ycc_matrix(
    ycc: Ycc,
    surface_format: u32,
    name: *const c_char,
) -> Ycc {
    // SAFETY: The caller holds the NSString until this operation returns.
    let name = (!name.is_null()).then(|| unsafe { CStr::from_ptr(name) }.to_bytes());
    ycc.with_matrix(surface_format, name)
}

// SAFETY: Unique native/texture.h entry. Addresses are integer offsets only.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_x420_layout(
    plane: Plane,
    root: usize,
    base: usize,
    allocation: usize,
    element: usize,
    bpp: usize,
    crop: Extent,
) -> bool {
    plane.x420(root, base, allocation, element, bpp, crop)
}

// SAFETY: Unique native/texture.h entry with copied plane geometry.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_plane_image(
    plane: Plane,
    allocation: usize,
    bpp: usize,
    planes: usize,
) -> Image {
    plane.image(allocation, bpp, planes)
}

// SAFETY: Unique native/texture.h entry with copied descriptor and plane sizes.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_plane_crop(plane: Plane, requested: Extent) -> Extent {
    plane.crop(requested)
}

// SAFETY: Unique native/texture.h entry with scalar inputs.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_second_plane(
    planes: usize,
    index: usize,
    format: usize,
    order: u8,
) -> Second {
    Second::select(planes, index, format, order)
}

/// # Safety
/// Pass the unmodified role returned by pectin_metal_second_plane.
// SAFETY: Unique native/texture.h entry. Both planes are supplied by value.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_second_image(
    role: Second,
    first: Plane,
    crop: Extent,
    second: Plane,
) -> SecondImage {
    match role.image(first, crop, second) {
        None => SecondImage::default(),
        Some((bytes, chroma)) => SecondImage {
            bytes,
            chroma,
            valid: true,
        },
    }
}

// SAFETY: Sole definition in the plug-in. pixels.h supplies nonzero block dimensions.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_texture_image(
    block: Block,
    width: usize,
    height: usize,
    multisample: bool,
) -> Image {
    block.image(width, height, multisample)
}

// SAFETY: Same block contract as pectin_metal_texture_image. The caller owns the returned arrays.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_texture_mips(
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

#[repr(C)]
struct ViewResult {
    refusal: *const c_char,
    view: View,
}

const _: () = {
    assert!(size_of::<Descriptor>() == 56 && align_of::<Descriptor>() == 8);
    assert!(offset_of!(Descriptor, kind) == 0 && offset_of!(Descriptor, depth) == 8);
    assert!(offset_of!(Descriptor, array_length) == 16 && offset_of!(Descriptor, samples) == 24);
    assert!(offset_of!(Descriptor, format) == 32 && offset_of!(Descriptor, levels) == 40);
    assert!(offset_of!(Descriptor, iosurface) == 48 && offset_of!(Descriptor, compositor) == 49);
    assert!(
        offset_of!(Descriptor, window_server) == 50 && offset_of!(Descriptor, compressed) == 51
    );
    assert!(offset_of!(Descriptor, texel_format) == 52 && offset_of!(Descriptor, pvrtc) == 53);
    assert!(size_of::<Check>() == 8 && align_of::<Check>() == 4);
    assert!(offset_of!(Check, refusal) == 0 && offset_of!(Check, check_pvrtc) == 4);
    assert!(offset_of!(Check, check_swizzle) == 5);
    assert!(size_of::<Limits>() == 32 && align_of::<Limits>() == 8);
    assert!(offset_of!(Limits, dimension) == 0 && offset_of!(Limits, dimension_2d) == 8);
    assert!(offset_of!(Limits, dimension_3d) == 16 && offset_of!(Limits, layers) == 24);
    assert!(size_of::<SizeCheck>() == 16 && align_of::<SizeCheck>() == 8);
    assert!(offset_of!(SizeCheck, dimension) == 0 && offset_of!(SizeCheck, layers) == 8);
    assert!(size_of::<Parent>() == 56 && align_of::<Parent>() == 8);
    assert!(offset_of!(Parent, kind) == 0 && offset_of!(Parent, format) == 8);
    assert!(offset_of!(Parent, levels) == 16 && offset_of!(Parent, images) == 24);
    assert!(offset_of!(Parent, base_level) == 32 && offset_of!(Parent, base_slice) == 40);
    assert!(offset_of!(Parent, swizzle) == 48);
    assert!(size_of::<Root>() == 280 && align_of::<Root>() == 8);
    assert!(offset_of!(Root, format) == 0 && offset_of!(Root, width) == 8);
    assert!(offset_of!(Root, height) == 16 && offset_of!(Root, depth) == 24);
    assert!(offset_of!(Root, levels) == 32 && offset_of!(Root, offsets) == 40);
    assert!(offset_of!(Root, pitches) == 160);
    assert!(size_of::<Request>() == 64 && align_of::<Request>() == 8);
    assert!(offset_of!(Request, kind) == 0 && offset_of!(Request, format) == 8);
    assert!(offset_of!(Request, level) == 16 && offset_of!(Request, levels) == 24);
    assert!(offset_of!(Request, slice) == 32 && offset_of!(Request, slices) == 40);
    assert!(offset_of!(Request, swizzle) == 48 && offset_of!(Request, block_height) == 52);
    assert!(offset_of!(Request, same_block) == 53 && offset_of!(Request, texel_format) == 54);
    assert!(offset_of!(Request, pvrtc) == 55 && offset_of!(Request, same_size) == 56);
    assert!(size_of::<View>() == 320 && align_of::<View>() == 8);
    assert!(offset_of!(View, width) == 0 && offset_of!(View, height) == 8);
    assert!(offset_of!(View, depth) == 16 && offset_of!(View, images) == 24);
    assert!(offset_of!(View, base_level) == 32 && offset_of!(View, base_slice) == 40);
    assert!(offset_of!(View, base_offset) == 48 && offset_of!(View, swizzle) == 56);
    assert!(offset_of!(View, reuse) == 60 && offset_of!(View, mips) == 64);
    assert!(size_of::<ViewResult>() == 328 && align_of::<ViewResult>() == 8);
    assert!(offset_of!(ViewResult, refusal) == 0 && offset_of!(ViewResult, view) == 8);
};

// SAFETY: Unique texture.h export. A packed MTLTextureSwizzleChannels is a scalar.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_swizzle(swizzle: u32) -> u32 {
    descriptor::normalize_swizzle(swizzle)
}

// SAFETY: Unique texture.h export. Only copied Metal values and C booleans cross.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_descriptor(descriptor: Descriptor) -> Check {
    descriptor.check()
}

// SAFETY: Unique texture.h symbol for the immutable device limits read by Metal.
#[unsafe(no_mangle)]
static pectin_metal_texture_limits: Limits = TEXTURE_LIMITS;

// SAFETY: Unique texture.h export. The limits and dimensions are unsigned scalars.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_size(
    limits: Limits,
    kind: usize,
    width: usize,
    height: usize,
    depth: usize,
    layers: usize,
) -> SizeCheck {
    limits.check(kind, width, height, depth, layers)
}

// SAFETY: Unique texture.h export. pixels.h supplies a nonzero block height.
// Both tables are copied from zero-initialized texture ivars. Refusal strings
// are static. No pointer into the texture or its allocation crosses the call.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_view(parent: Parent, root: Root, request: Request) -> ViewResult {
    match request.plan(&parent, &root) {
        Ok(view) => ViewResult {
            refusal: core::ptr::null(),
            view,
        },
        Err(reason) => ViewResult {
            refusal: reason.as_ptr(),
            view: View::default(),
        },
    }
}
