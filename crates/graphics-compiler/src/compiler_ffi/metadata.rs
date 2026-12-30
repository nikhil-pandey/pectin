//! Published compute metadata and translated stage argument bindings.
//! The native pipeline owns the allocation. Its sampling override and
//! mutable variant list follow this immutable prefix and stay unborrowed.
use super::{Properties, Usage, pipeline};
use core::ffi::{c_int, c_void};
use core::mem::offset_of;
use pectin_graphics_air::compiler::Info;

#[repr(C)]
pub(super) struct Pipeline {
    template: *mut c_void,
    pub(super) info: Info,
    name: [u8; 128],
    pub(super) usage: Usage,
}

#[repr(C)]
struct Argument {
    offset: u32,
    buffer: u8,
    slot: u8,
    sampler: u8,
}

const _: () = {
    assert!(size_of::<Pipeline>() == 872 && align_of::<Pipeline>() == 8);
    assert!(offset_of!(Pipeline, template) == 0 && offset_of!(Pipeline, info) == 8);
    assert!(offset_of!(Pipeline, name) == 712 && offset_of!(Pipeline, usage) == 840);
    assert!(size_of::<Argument>() == 8 && align_of::<Argument>() == 4);
    assert!(offset_of!(Argument, offset) == 0 && offset_of!(Argument, buffer) == 4);
    assert!(offset_of!(Argument, slot) == 5 && offset_of!(Argument, sampler) == 6);
};

fn properties(p: Option<&Pipeline>, requested: usize, width: usize, height: usize) -> Properties {
    pipeline::properties(
        p.map(|p| &p.usage),
        p.map_or(0, |p| p.info.imageblock_pixel_bytes()),
        requested,
        width,
        height,
    )
}

/// # Safety
/// Retain the published pipeline through the query or pass null for a built-in kernel.
// SAFETY: Sole aggregate property query declared in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_properties(
    p: Option<&Pipeline>,
    requested: usize,
    width: usize,
    height: usize,
) -> Properties {
    properties(p, requested, width, height)
}

/// # Safety
/// Supply a live immutable pipeline prefix or null.
// SAFETY: Sole advertised thread limit declared in mfcs.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_max_threads(p: Option<&Pipeline>) -> u32 {
    properties(p, 0, 0, 0).advertised
}

/// # Safety
/// Supply a live immutable pipeline prefix or null.
// SAFETY: Sole thread capacity query declared in mfcs.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_most_threads(p: Option<&Pipeline>) -> u32 {
    properties(p, 0, 0, 0).capacity
}

/// # Safety
/// Supply a live immutable pipeline prefix or null.
// SAFETY: Sole threadgroup buffer mask query declared in mfcs.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_tg_buffer_mask(p: Option<&Pipeline>) -> u32 {
    p.map_or(0, |p| p.info.threadgroup_mask())
}

/// # Safety
/// Supply a live immutable pipeline prefix or null.
// SAFETY: Sole threadgroup buffer size query declared in mfcs.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_tg_buffer_size(p: Option<&Pipeline>, index: u32) -> u32 {
    p.map_or(0, |p| p.info.threadgroup_size(index))
}

/// # Safety
/// Supply a live immutable pipeline prefix or null.
// SAFETY: Sole imageblock pixel size query declared in mfcs.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_imageblock_pixel_bytes(p: Option<&Pipeline>) -> u32 {
    p.map_or(0, |p| p.info.imageblock_pixel_bytes())
}

/// # Safety
/// Supply a live immutable pipeline prefix or null.
// SAFETY: Sole tile target mask query declared in mfcs.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_tile_rt_mask(p: Option<&Pipeline>) -> u32 {
    p.map_or(0, |p| p.info.tile_rt_mask())
}

/// # Safety
/// Supply a live immutable pipeline prefix or null.
// SAFETY: Sole texture write mask query declared in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_tex_write_mask(p: Option<&Pipeline>) -> u32 {
    p.map_or(0, |p| p.usage.tex_write_mask)
}

/// # Safety
/// Supply a live immutable pipeline prefix or null.
// SAFETY: Sole argument pointer query declared in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_reads_addresses(p: Option<&Pipeline>) -> c_int {
    c_int::from(p.is_some_and(|p| p.info.reads_addresses()))
}

/// # Safety
/// Provide separate writable output for a present resource.
unsafe fn argument(info: &Info, index: u32, output: *mut Argument) -> c_int {
    let Some((offset, buffer, slot, sampler)) = info.argument_resource(index) else {
        return 0;
    };
    // SAFETY: The successful lookup guarantees output storage. Failed
    // queries leave even an absent output untouched.
    unsafe {
        output.write(Argument {
            offset,
            buffer,
            slot,
            sampler: u8::from(sampler),
        });
    }
    1
}

/// # Safety
/// Retain the published pipeline and lend disjoint output on success.
// SAFETY: Sole compute resource query declared in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_arg_resource(
    p: &Pipeline,
    index: u32,
    output: *mut Argument,
) -> c_int {
    // SAFETY: The caller supplies the selected binding's storage.
    unsafe { argument(&p.info, index, output) }
}

/// # Safety
/// Retain the selected translated stage and lend disjoint output on success.
// SAFETY: Sole render resource query declared in mfcs_render.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_render_arg_resource(
    vertex: *const Info,
    fragment: *const Info,
    stage: c_int,
    index: u32,
    output: *mut Argument,
) -> c_int {
    let info = if stage == 0 { vertex } else { fragment };
    // SAFETY: The selected stage has published its initialized AIR record.
    unsafe { argument(&*info, index, output) }
}
