//! C exports for graphics/compiler/mfcs_render.h.
#![allow(unsafe_code, reason = "C exports for the native Metal render pipeline")]

#[cfg(test)]
pub(crate) mod parity;

mod lifetime;
#[cfg(native_config_test)]
pub(crate) use lifetime::detach;
#[cfg(native_mfcs_test)]
pub(crate) use lifetime::{cancel_queued, capture_status, debug_counts, set_thread_limit};
#[cfg(any(native_pipeline_test, native_mfcs_test))]
pub(crate) use lifetime::{create_render_pipeline, destroy_render_pipeline};
mod pipeline;
#[cfg(native_mip_cache)]
pub(crate) use pipeline::check_joining;
#[cfg(all(native_pipeline_test, feature = "comparison"))]
pub(crate) use pipeline::translation_slots;
pub(crate) use pipeline::{Condition, Mutex, PipelineStorage, VariantStorage};
#[cfg(native_config_test)]
pub(crate) use pipeline::{Runner, pthread_self};
mod thread;
mod translation;
pub(crate) mod variants;

use crate::compiler_ffi::{Argument, argument};
use crate::render;

use core::ffi::{CStr, c_char, c_int, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::sync::atomic::{AtomicBool, Ordering};
use render::{Constants, KeyStage, PipelineState};

// SAFETY: Both functions are declared in stdlib.h. Keep the platform's
// integer parsing, including whitespace, signs and non-numeric strings.
unsafe extern "C" {
    fn getenv(name: *const c_char) -> *const c_char;
    fn atoi(value: *const c_char) -> c_int;
}

pub(crate) fn integer_setting(name: &CStr) -> Option<i32> {
    // SAFETY: Read the terminated value immediately, before any other lookup.
    unsafe {
        let value = getenv(name.as_ptr());
        (!value.is_null()).then(|| atoi(value))
    }
}

#[repr(C)]
pub(crate) struct Descriptor {
    vs_bitcode: *const c_void,
    vs_size: usize,
    vs_name: *const c_char,
    fs_bitcode: *const c_void,
    fs_size: usize,
    pub(crate) fs_name: *const c_char,
    linked: MaybeUninit<[*const c_void; 2]>,
    vs_linked_count: u32,
    fs_linked_count: u32,
    pub(crate) state: PipelineState,
    vs_constants: *const Constants,
    fs_constants: *const Constants,
    pub(crate) fs_config: u8,
    topology_class: u8,
    pub(crate) defer_translation: u8,
}

impl Descriptor {
    /// # Safety
    /// Retain the selected bitcode allocation for its entire reported length.
    unsafe fn module(&self, fragment: bool) -> &[u8] {
        let (bytes, len) = if fragment {
            (self.fs_bitcode, self.fs_size)
        } else {
            (self.vs_bitcode, self.vs_size)
        };
        if len == 0 {
            return &[];
        }
        // SAFETY: Each present module is immutable and retained by the caller.
        unsafe { core::slice::from_raw_parts(bytes.cast(), len) }
    }
}

#[cfg(any(native_pipeline_test, native_mfcs_test))]
impl Descriptor {
    #[cfg(all(native_pipeline_test, feature = "comparison"))]
    pub(crate) fn select_stages(&mut self, vertex: &CStr, fragment: Option<&CStr>) {
        self.vs_name = vertex.as_ptr();
        self.fs_name = fragment.map_or(core::ptr::null(), CStr::as_ptr);
        self.fs_bitcode = fragment.map_or(core::ptr::null(), |_| self.vs_bitcode);
        self.fs_size = fragment.map_or(0, |_| self.vs_size);
    }

    #[cfg(any(native_split_pass, native_mfcs_test))]
    pub(crate) fn split_fragment(&mut self, module: &[u8]) {
        self.fs_bitcode = module.as_ptr().cast();
        self.fs_size = module.len();
    }

    #[cfg(native_mfcs_test)]
    pub(crate) fn topology(&mut self, class: u8) {
        self.topology_class = class;
    }

    #[cfg(native_mfcs_test)]
    pub(crate) fn constant_tables(&mut self, vertex: &Constants, fragment: &Constants) {
        self.vs_constants = vertex;
        self.fs_constants = fragment;
    }

    #[cfg(native_mfcs_test)]
    pub(crate) fn selected_constants(&mut self, tables: &[Constants; 2]) {
        if *tables[0].raw().0 != [0; 2] {
            self.vs_constants = &tables[0];
        }
        if *tables[1].raw().0 != [0; 2] {
            self.fs_constants = &tables[1];
        }
    }

    #[cfg(native_mfcs_test)]
    pub(crate) fn fragment_links(&mut self, linked: *const c_void, count: u32) {
        self.linked.write([core::ptr::null(), linked]);
        self.fs_linked_count = count;
    }

    pub(crate) fn target_fixture(
        module: &[u8],
        vertex: &CStr,
        fragment: &CStr,
        pixel_format: u32,
        factors: Option<[u8; 3]>,
    ) -> Self {
        // SAFETY: The descriptor stores raw pointers, numbers and a pair of
        // optional linked arrays. Zero selects no links, constants or flags.
        let mut descriptor: Self = unsafe { core::mem::zeroed() };
        descriptor.vs_bitcode = module.as_ptr().cast();
        descriptor.vs_size = module.len();
        descriptor.vs_name = vertex.as_ptr();
        descriptor.fs_bitcode = module.as_ptr().cast();
        descriptor.fs_size = module.len();
        descriptor.fs_name = fragment.as_ptr();
        descriptor.state.set_target(pixel_format, factors);
        descriptor
    }
}

/// # Safety
/// Retain the immutable descriptor and both live stages until return.
/// Initialize selected attributes, layouts and color formats and append
/// accepted attributes to the exclusive, empty 16-entry native arrays.
unsafe fn render_inputs(
    inputs: render::ShaderInputs,
    d: *const Descriptor,
    indirect: impl FnOnce() -> bool,
    float_input: impl Fn(u8) -> bool,
    append: impl FnMut(u8, u8, u8),
) -> render::InputStatus {
    if let Err(status) = inputs.validate(
        indirect,
        // SAFETY: Only fetched colors below eight are read.
        |i| unsafe { (*d).state.color[i].pixel_format != 0 },
        // SAFETY: A nonzero input mask requires this flag.
        || unsafe { (*d).state.has_vertex_desc != 0 },
    ) {
        return status;
    }
    inputs.attributes(
        // SAFETY: Only selected locations below 16 are visited.
        |i| unsafe { (*d).state.attr[i].format },
        // SAFETY: Only supported formats need a buffer.
        |i| unsafe { (*d).state.attr[i].buffer },
        // SAFETY: The selected buffer has been checked against the 31-slot limit.
        |slot| unsafe { (*d).state.layout[slot].step_function },
        float_input,
        append,
    )
}

#[repr(C)]
struct OwnedKey {
    bytes: *mut MaybeUninit<u8>,
    len: usize,
    capacity: usize,
}

const _: () = {
    assert!(size_of::<OwnedKey>() == 24 && align_of::<OwnedKey>() == 8);
    assert!(offset_of!(OwnedKey, len) == 8 && offset_of!(OwnedKey, capacity) == 16);
};

/// # Safety
/// Lend live, immutable constants and terminated names for both stages.
unsafe fn share_key(d: &Descriptor, disk: bool) -> OwnedKey {
    let stages = [
        (d.vs_bitcode, d.vs_size, d.vs_name, d.vs_constants),
        (d.fs_bitcode, d.fs_size, d.fs_name, d.fs_constants),
    ]
    .map(|(module, size, name, table)| KeyStage {
        address: if disk { 0 } else { module.addr() },
        size,
        name: if name.is_null() {
            &[0]
        } else {
            // SAFETY: The caller supplies a live, terminated function name.
            unsafe { CStr::from_ptr(name) }.to_bytes_with_nul()
        },
        // SAFETY: The optional table is live and immutable for this serialization.
        constants: unsafe { table.as_ref() },
    });
    let Some(data) = d.state.key_bytes(stages, d.topology_class, d.fs_config) else {
        return OwnedKey {
            bytes: core::ptr::null_mut(),
            len: 0,
            capacity: 0,
        };
    };
    let (bytes, len, capacity) = data.into_raw_parts();
    OwnedKey {
        bytes,
        len,
        capacity,
    }
}

/// # Safety
/// Lend the two terminated names of an unlinked deferred descriptor and
/// its new pipeline's disjoint, zeroed name buffers until return.
unsafe fn deferred_names(d: &Descriptor, names: &mut templates::Names) -> bool {
    let source = [d.vs_name, d.fs_name].map(|name| {
        // SAFETY: Both stages have a live, terminated name for this call.
        unsafe { CStr::from_ptr(name) }.to_bytes_with_nul()
    });
    templates::save_names(source, names)
}

impl OwnedKey {
    /// # Safety
    /// Lend a live successful serialization from share_key
    /// with initialized mask-selected rows, immutable for this borrow.
    unsafe fn as_bytes(&self) -> &[u8] {
        // SAFETY: Serialization omits padding and every unselected row.
        unsafe { core::slice::from_raw_parts(self.bytes.cast(), self.len) }
    }
}

/// # Safety
/// Hold the registry lock until retaining the returned pipeline or publishing
/// the new one. The synchronous cursor must advance over live, immutable local
/// keys without unwinding or retaining its argument. All keys must satisfy
/// OwnedKey::as_bytes. Lend the descriptor and optional constant tables, plus
/// disjoint fresh descriptor storage and the new pipeline's zeroed tables and
/// saved names. Keep that storage and the bitcode stable until destruction.
unsafe fn share_deferred(
    mut head: *mut c_void,
    key: &OwnedKey,
    fields: impl Fn(*mut c_void) -> (*mut c_void, *const OwnedKey),
    d: &Descriptor,
    out: *mut Descriptor,
    names: &templates::Names,
    tables: &mut [Constants; 2],
) -> *mut c_void {
    let candidates = core::iter::from_fn(|| {
        if head.is_null() {
            return None;
        }
        let pipeline = head;
        let (next, candidate) = fields(pipeline);
        head = next;
        // SAFETY: This key lives until the registry lock is released.
        let bytes = unsafe { (*candidate).as_bytes() };
        Some((pipeline, bytes))
    });
    // SAFETY: The caller retains the newly serialized key across the lookup.
    if let Some(pipeline) = templates::shared_pipeline(unsafe { key.as_bytes() }, candidates) {
        return pipeline;
    }

    // SAFETY: malloc supplied disjoint, aligned storage for one descriptor.
    // Copy the record including padding before rebasing its borrowed fields.
    let copy = unsafe {
        out.copy_from_nonoverlapping(d, 1);
        &mut *out
    };
    copy.vs_name = names[0].as_ptr().cast();
    copy.fs_name = names[1].as_ptr().cast();
    copy.linked.write([core::ptr::null(); 2]);
    copy.vs_linked_count = 0;
    copy.fs_linked_count = 0;
    for (slot, table) in [&mut copy.vs_constants, &mut copy.fs_constants]
        .into_iter()
        .zip(tables)
    {
        // SAFETY: Each non-null pointer is a live table. MaybeUninit copies
        // inactive rows without interpreting them as initialized bytes.
        if let Some(source) = unsafe { slot.as_ref() } {
            *table = *source;
            *slot = table;
        }
    }
    core::ptr::null_mut()
}

/// # Safety
/// Transfer one unchanged key after its final reader, or a zeroed record.
unsafe fn release_key(key: OwnedKey) {
    if !key.bytes.is_null() {
        // SAFETY: Reconstruct the same allocation after its final native use.
        drop(unsafe { Vec::from_raw_parts(key.bytes, key.len, key.capacity) });
    }
}

const _: () = {
    assert!(size_of::<Descriptor>() == 720 && align_of::<Descriptor>() == 8);
    assert!(offset_of!(Descriptor, vs_bitcode) == 0);
    assert!(offset_of!(Descriptor, vs_size) == 8);
    assert!(offset_of!(Descriptor, vs_name) == 16);
    assert!(offset_of!(Descriptor, fs_bitcode) == 24);
    assert!(offset_of!(Descriptor, fs_size) == 32);
    assert!(offset_of!(Descriptor, fs_name) == 40);
    assert!(offset_of!(Descriptor, vs_constants) == 696);
    assert!(offset_of!(Descriptor, fs_constants) == 704);
    assert!(offset_of!(Descriptor, fs_config) == 712);
    assert!(offset_of!(Descriptor, topology_class) == 713);
    assert!(offset_of!(Descriptor, defer_translation) == 714);
    assert!(offset_of!(Descriptor, linked) == 48);
    assert!(offset_of!(Descriptor, vs_linked_count) == 64);
    assert!(offset_of!(Descriptor, fs_linked_count) == 68);
    assert!(offset_of!(Descriptor, state) == 72);
};

// The translator publishes each read-only flag independently. Access the
// other stage fields only after publication or as the exclusive translator.
// Never borrow the whole prefix across a concurrent translation.
#[repr(C)]
pub(crate) struct NativeStage {
    pub(crate) read_only: AtomicBool,
    template: *mut c_void,
    packed: pectin_graphics_v3d::compiler::Blob,
    options: *const c_void,
    pub(crate) info: pectin_graphics_air::compiler::Info,
    pub(crate) tex_mask: u32,
    smp_mask: u32,
    tmu_tex_mask: u32,
    tmu_smp_mask: u32,
    tmu_tex_smp: [u32; 16],
}

#[repr(C)]
pub(crate) struct PipelinePrefix {
    pub(crate) name: [c_char; 160],
    pub(crate) fixed: bool,
    vertex_only: bool,
    pub(crate) vs: NativeStage,
    pub(crate) fs: NativeStage,
}

const _: () = {
    assert!(size_of::<NativeStage>() == 840 && align_of::<NativeStage>() == 8);
    assert!(offset_of!(NativeStage, read_only) == 0 && offset_of!(NativeStage, template) == 8);
    assert!(offset_of!(NativeStage, packed) == 16 && offset_of!(NativeStage, options) == 48);
    assert!(offset_of!(NativeStage, info) == 56 && offset_of!(NativeStage, tex_mask) == 760);
    assert!(
        offset_of!(NativeStage, smp_mask) == 764 && offset_of!(NativeStage, tmu_tex_mask) == 768
    );
    assert!(
        offset_of!(NativeStage, tmu_smp_mask) == 772 && offset_of!(NativeStage, tmu_tex_smp) == 776
    );
    assert!(size_of::<PipelinePrefix>() == 1848 && align_of::<PipelinePrefix>() == 8);
    assert!(offset_of!(PipelinePrefix, name) == 0 && offset_of!(PipelinePrefix, fixed) == 160);
    assert!(offset_of!(PipelinePrefix, vertex_only) == 161);
    assert!(offset_of!(PipelinePrefix, vs) == 168 && offset_of!(PipelinePrefix, fs) == 1008);
};

impl PipelinePrefix {
    /// # Safety
    /// Keep the pipeline alive. Until translation finishes the two flags
    /// may only be accessed atomically and grant no access to other fields.
    unsafe fn read_only(pipeline: *const Self) -> (bool, bool) {
        // SAFETY: These zero-initialized flags are published independently
        // with relaxed stores. Read them in vertex then fragment order.
        unsafe {
            (
                (*pipeline).vs.read_only.load(Ordering::Relaxed),
                (*pipeline).fs.read_only.load(Ordering::Relaxed),
            )
        }
    }
}

/// # Safety
/// Retain the selected translated stage and lend disjoint output for a
/// successful lookup. A failed query leaves the output untouched.
pub(crate) unsafe fn render_argument(
    pipeline: *const c_void,
    stage: c_int,
    index: u32,
    output: *mut Argument,
) -> c_int {
    let p = pipeline.cast::<PipelinePrefix>();
    // SAFETY: Only the selected stage needs to have been published.
    unsafe {
        let info = if stage == 0 {
            &(*p).vs.info
        } else {
            &(*p).fs.info
        };
        argument(info, index, output)
    }
}

/// # Safety
/// Uphold render_argument's stage lifetime and output requirements.
// SAFETY: Sole implementation of the render resource query in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pipeline_arg_resource(
    pipeline: *const c_void,
    stage: c_int,
    index: u32,
    output: *mut Argument,
) -> c_int {
    // SAFETY: The encoder retains the pipeline throughout the query.
    unsafe { render_argument(pipeline, stage, index, output) }
}

#[cfg(all(native_pipeline_test, feature = "comparison"))]
/// # Safety
/// Retain a synchronously translated pipeline until inspection completes.
pub(crate) unsafe fn published_stages<T>(
    pipeline: *const c_void,
    inspect: impl FnOnce(
        &pectin_graphics_air::compiler::Info,
        &pectin_graphics_air::compiler::Info,
        u32,
        u32,
    ) -> T,
) -> T {
    let p = pipeline.cast::<PipelinePrefix>();
    // SAFETY: Both AIR records and fragment masks are immutable after
    // publication. The references are scoped to this inspection.
    unsafe {
        inspect(
            &(*p).vs.info,
            &(*p).fs.info,
            (*p).fs.tex_mask,
            (*p).fs.smp_mask,
        )
    }
}

/// # Safety
/// Retain the pipeline for the duration of this query, including while a
/// worker still owns its unpublished translation.
// SAFETY: Sole implementation of the Metal pipeline query in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pipeline_writes_memory(pipeline: *const PipelinePrefix) -> c_int {
    // SAFETY: Only the two independently published flags are sampled.
    let (vertex, fragment) = unsafe { PipelinePrefix::read_only(pipeline) };
    render::draw::writes_memory(vertex, fragment).into()
}

use crate::render::templates;
impl Descriptor {
    fn stages(&self) -> templates::Stages {
        templates::Stages {
            vertex: !self.vs_bitcode.is_null(),
            fragment: !self.fs_bitcode.is_null(),
            vertex_linked: self.vs_linked_count != 0,
            fragment_linked: self.fs_linked_count != 0,
        }
    }
}

/// # Safety
/// Keep the descriptor, optional terminated vertex name and vertex bitcode
/// live and immutable. Lend an exclusive, disjoint flag.
unsafe fn fixed_position(d: &Descriptor, first: u8, buffers: u32, fixed: &mut bool) {
    let result = d.stages().fixed_position(
        &d.state,
        first,
        buffers,
        d.vs_size,
        || {
            // SAFETY: The supplied name, if present, is a live C string.
            (!d.vs_name.is_null()).then(|| unsafe { CStr::from_ptr(d.vs_name) }.to_bytes())
        },
        || {
            // SAFETY: The retained descriptor lends its complete vertex module.
            pectin_graphics_v3d::compiler::digest(&[unsafe { d.module(false) }])
        },
    );
    if let Some(matches) = result {
        *fixed = matches;
    }
}
