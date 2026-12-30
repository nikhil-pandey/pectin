//! The device owns the system calls and sample storage. No caller address,
//! buffer or process string crosses into Rust.
#![allow(unsafe_code, reason = "unique native/capabilities.h exports")]

use crate::capabilities::{self, Memory, Profile, Samples, Views};
use core::ffi::{CStr, c_char};
use core::mem::{align_of, offset_of, size_of};
use core::ptr;

#[repr(C)]
struct Family {
    program: *const c_char,
    library: *const c_char,
    symbol: *const c_char,
    alternative: *const c_char,
    supported: bool,
}

const _: () = {
    assert!(size_of::<Views>() == 1);
    assert!(size_of::<Profile>() == 72 && align_of::<Profile>() == 4);
    assert!(
        offset_of!(Profile, feature_profile) == 0 && offset_of!(Profile, read_write_textures) == 4
    );
    assert!(
        offset_of!(Profile, argument_buffers) == 8 && offset_of!(Profile, argument_samplers) == 12
    );
    assert!(
        offset_of!(Profile, linear_alignment) == 16 && offset_of!(Profile, surface_alignment) == 20
    );
    assert!(
        offset_of!(Profile, constant_alignment) == 24
            && offset_of!(Profile, texture_buffer_width) == 28
    );
    assert!(offset_of!(Profile, viewports) == 32 && offset_of!(Profile, threads_per_axis) == 36);
    assert!(
        offset_of!(Profile, depth24_stencil8) == 40
            && offset_of!(Profile, raster_order_groups) == 41
    );
    assert!(
        offset_of!(Profile, programmable_samples) == 42
            && offset_of!(Profile, barycentric_coordinates) == 43
    );
    assert!(
        offset_of!(Profile, bc_compression) == 44 && offset_of!(Profile, counter_sampling) == 45
    );
    assert!(offset_of!(Profile, float_filtering) == 46 && offset_of!(Profile, float_msaa) == 47);
    assert!(
        offset_of!(Profile, query_texture_lod) == 48
            && offset_of!(Profile, nonuniform_groups) == 49
    );
    assert!(
        offset_of!(Profile, render_function_pointers) == 50
            && offset_of!(Profile, pull_interpolation) == 51
    );
    assert!(
        offset_of!(Profile, function_pointers) == 52
            && offset_of!(Profile, dynamic_libraries) == 53
    );
    assert!(
        offset_of!(Profile, raytracing) == 54 && offset_of!(Profile, primitive_motion_blur) == 55
    );
    assert!(offset_of!(Profile, unified_memory) == 56 && offset_of!(Profile, low_power) == 57);
    assert!(offset_of!(Profile, headless) == 58 && offset_of!(Profile, removable) == 59);
    assert!(
        offset_of!(Profile, legacy_feature_sets) == 60 && offset_of!(Profile, priority_band) == 61
    );
    assert!(
        offset_of!(Profile, dynamic_stride) == 62
            && offset_of!(Profile, indirect_command_buffers) == 63
    );
    assert!(offset_of!(Profile, surface_buffers) == 64 && offset_of!(Profile, srgb_writes) == 65);
    assert!(offset_of!(Profile, bgr10a2) == 66 && offset_of!(Profile, display_p3) == 67);
    assert!(
        offset_of!(Profile, framebuffer_read) == 68 && offset_of!(Profile, texture_swizzle) == 69
    );
    assert!(offset_of!(Profile, compute_stage_input) == 70);
    assert!(size_of::<Family>() == 40 && align_of::<Family>() == 8);
    assert!(offset_of!(Family, program) == 0 && offset_of!(Family, library) == 8);
    assert!(offset_of!(Family, symbol) == 16 && offset_of!(Family, alternative) == 24);
    assert!(offset_of!(Family, supported) == 32);
    assert!(size_of::<Memory>() == 16 && align_of::<Memory>() == 8);
    assert!(offset_of!(Memory, max_buffer) == 0 && offset_of!(Memory, shared) == 8);
    assert!(size_of::<Samples>() == 36 && align_of::<Samples>() == 4);
    assert!(offset_of!(Samples, positions) == 0 && offset_of!(Samples, supported) == 32);
};

// SAFETY: Unique capabilities.h symbol. The device reads these immutable
// values through an extern const declaration with the layout checked above.
#[unsafe(no_mangle)]
static pectin_metal_profile: Profile = capabilities::PROFILE;

// SAFETY: Unique capabilities.h symbol. All returned names are immutable
// NUL-terminated literals for the lifetime of the loaded plug-in.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_family(id: isize) -> Family {
    let rule = capabilities::family(id);
    Family {
        program: rule.program.map_or(ptr::null(), CStr::as_ptr),
        library: rule.library.map_or(ptr::null(), CStr::as_ptr),
        symbol: rule.symbol.map_or(ptr::null(), CStr::as_ptr),
        alternative: rule.alternative.map_or(ptr::null(), CStr::as_ptr),
        supported: rule.supported,
    }
}

// SAFETY: Unique capabilities.h symbol. Only unsigned byte counts cross.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_memory(bytes: u64) -> Memory {
    capabilities::memory(bytes)
}

// SAFETY: Unique capabilities.h symbol. The sample pattern is returned by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_samples(count: usize) -> Samples {
    capabilities::samples(count)
}

// SAFETY: Unique capabilities.h symbol. The native caller owns all view mappings.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_views(count: usize, offsets: bool) -> Views {
    capabilities::views(count, offsets)
}
