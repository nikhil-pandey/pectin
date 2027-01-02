//! Published compute metadata and translated stage argument bindings.
//! The sampling override and mutable variant list follow the immutable
//! prefix and stay unborrowed during queries.
use super::{Properties, Usage, pipeline};
use core::ffi::{c_int, c_void};
use core::mem::offset_of;
use pectin_graphics_air::compiler::Info;

#[repr(C)]
pub(crate) struct Pipeline {
    pub(super) template: *mut c_void,
    pub(crate) info: Info,
    pub(super) name: [u8; 128],
    pub(super) usage: Usage,
}

#[repr(C)]
pub(super) struct Storage {
    pub(super) metadata: Pipeline,
    exact: u32,
    pub(super) variants: *mut c_void,
    count: u32,
}

/// # Safety
/// Hold the completed compute pipeline and its variants unchanged.
#[cfg(all(native_pipeline_test, feature = "comparison"))]
pub(crate) unsafe fn versions(pipeline: *mut c_void, bounded: &mut u8) -> u32 {
    // SAFETY: The head, when present, has an initialized variant key.
    unsafe {
        let storage = &*pipeline.cast::<Storage>();
        if !storage.variants.is_null() {
            *bounded = (*storage.variants.cast::<super::cache::Node>()).key.bounded;
        }
        storage.count
    }
}

/// # Safety
/// Pass null or retain the pipeline and exclusive access to its sampling
/// override before dispatch selects any variants.
pub(crate) unsafe fn set_exact_sampling(pipeline: *mut c_void, mask: u32) {
    if !pipeline.is_null() {
        // SAFETY: The caller owns this field, outside the published prefix.
        unsafe { (*pipeline.cast::<Storage>()).exact = mask };
    }
}

/// # Safety
/// Supply a private pipeline or null, as required by set_exact_sampling.
// SAFETY: Sole Metal sampling override declared by mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_set_exact_sampling(pipeline: *mut c_void, mask: u32) {
    // SAFETY: Metal sets the override before publishing this kernel.
    unsafe { set_exact_sampling(pipeline, mask) };
}

#[repr(C)]
#[cfg_attr(native_pipeline_test, derive(Default))]
pub(crate) struct Argument {
    pub(crate) offset: u32,
    pub(crate) buffer: u8,
    pub(crate) slot: u8,
    pub(crate) sampler: u8,
}

const _: () = {
    assert!(size_of::<Pipeline>() == 872 && align_of::<Pipeline>() == 8);
    assert!(offset_of!(Pipeline, template) == 0 && offset_of!(Pipeline, info) == 8);
    assert!(offset_of!(Pipeline, name) == 712 && offset_of!(Pipeline, usage) == 840);
    assert!(size_of::<Storage>() == 896 && align_of::<Storage>() == 8);
    assert!(offset_of!(Storage, metadata) == 0 && offset_of!(Storage, exact) == 872);
    assert!(offset_of!(Storage, variants) == 880 && offset_of!(Storage, count) == 888);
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

impl Pipeline {
    /// # Safety
    /// Retain the immutable shader template for this pipeline.
    pub(crate) unsafe fn static_shared(&self) -> u32 {
        // SAFETY: The pipeline keeps its template and shared-size field live.
        unsafe { crate::nir_ffi::shared(self.template) }
    }
}

/// # Safety
/// Supply a published pipeline or null. Keep its template live during the query.
// SAFETY: Sole Metal static memory query declared by mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_static_shared(p: Option<&Pipeline>) -> u32 {
    // SAFETY: A non-null prefix owns a live Mesa template.
    p.map_or(0, |pipeline| unsafe { pipeline.static_shared() })
}

#[cfg(native_mfcs_test)]
impl Pipeline {
    pub(crate) fn max_threads(&self) -> u32 {
        properties(Some(self), 0, 0, 0).advertised
    }
}

/// # Safety
/// Supply a live immutable pipeline prefix or null.
// SAFETY: Sole texture write mask query declared in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_tex_write_mask(p: Option<&Pipeline>) -> u32 {
    p.map_or(0, |p| p.usage.tex_write_mask)
}

/// # Safety
/// Retain the published pipeline and its immutable NIR template during the
/// complete resource scan, as required by the Metal texture query.
// SAFETY: Sole unsampled texture query declared by mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_unsampled_textures(p: &Pipeline) -> u32 {
    // SAFETY: The caller keeps the template and every instruction unchanged.
    let usage = unsafe { crate::tmu_ffi::scan(p.template, Some(crate::texture::SLOTS as u32)) };
    crate::texture::tmu::unsampled(p.usage.tex_read_mask, usage.tmu_textures)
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
