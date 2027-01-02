//! The Metal creator allocates each render pipeline at its final address.
//! Pthreads initializes the mutex and condition variable in place. The
//! native compiler checks the SDK layouts of those two opaque fields.

use super::{Descriptor, OwnedKey, PipelinePrefix, release_key};
use crate::compiler_ffi::{calloc, free, snprintf, startup};
use crate::nir_ffi::ralloc_free;
use crate::render::stage::VariantKey;
use crate::render::{Blend, Color, ColorPlan, Constants, Samples, VertexLayout, templates::Names};
use crate::schedule::{ReferenceEvent, References, Translation};
use crate::specialization::{Fields, Wanted};
use crate::texture::tmu::{DRAW_UNITS, Unit};
use core::ffi::{c_char, c_int, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use pectin_graphics_v3d::compiler::RenderStorage;

#[repr(C)]
#[derive(Copy, Clone)]
pub(crate) struct Multisample {
    msaa: bool,
    pub(super) alpha_to_coverage: bool,
    pub(super) alpha_to_one: bool,
    pub(super) points: bool,
    pub(super) clip_distances: u8,
    logic_op: u8,
    pub(crate) software_blend: bool,
    blend: [Blend; 8],
}

// The Linux AArch64 comparison uses glibc's six-word mutex. Both Darwin
// architectures use eight. All three condition variables occupy six words.
const MUTEX_WORDS: usize = if cfg!(all(
    target_os = "linux",
    target_arch = "aarch64",
    target_env = "gnu"
)) {
    6
} else {
    8
};

pub(crate) type Mutex = [MaybeUninit<u64>; MUTEX_WORDS];
pub(crate) type Condition = [MaybeUninit<u64>; 6];

// pthread_t is an opaque pointer on Darwin and unsigned long on glibc.
#[cfg(target_os = "linux")]
pub(crate) type Runner = usize;
#[cfg(not(target_os = "linux"))]
pub(crate) type Runner = *mut c_void;

// The pipeline mutex protects the list, state and runner identity. Keys and
// serial numbers are immutable after insertion. The compiling worker alone
// can access outputs and the diagnostic until it publishes completion.
#[repr(C)]
pub(crate) struct VariantStorage {
    pub(super) key: VariantKey,
    pub(crate) program: RenderStorage,
    pub(crate) units: [Unit; DRAW_UNITS],
    pub(crate) nunits: u32,
    pub(super) tex32: u32,
    pub(crate) mip_used: u32,
    pub(crate) serial: u32,
    pub(super) state: u32,
    pub(super) runner: Runner,
    pub(super) ok: bool,
    pub(super) error: [c_char; 256],
    pub(super) next: *mut c_void,
}

const _: () = {
    assert!(size_of::<VariantStorage>() == 1648 && align_of::<VariantStorage>() == 8);
    assert!(offset_of!(VariantStorage, key) == 0 && offset_of!(VariantStorage, program) == 1040);
    assert!(
        offset_of!(VariantStorage, units) == 1296 && offset_of!(VariantStorage, nunits) == 1344
    );
    assert!(
        offset_of!(VariantStorage, tex32) == 1348 && offset_of!(VariantStorage, mip_used) == 1352
    );
    assert!(
        offset_of!(VariantStorage, serial) == 1356 && offset_of!(VariantStorage, state) == 1360
    );
    assert!(offset_of!(VariantStorage, runner) == 1368 && offset_of!(VariantStorage, ok) == 1376);
    assert!(offset_of!(VariantStorage, error) == 1377 && offset_of!(VariantStorage, next) == 1640);
};

impl VariantStorage {
    /// # Safety
    /// Supply a live, pinned variant. Only the compiling thread may
    /// inspect the embedded program before successful publication.
    pub(super) unsafe fn program(entry: *mut c_void) -> *const c_void {
        // SAFETY: Project only this field. Other fields can be accessed
        // under the pipeline lock while V3D fills the worker's output.
        unsafe { (&raw const (*entry.cast::<Self>()).program).cast() }
    }
}

// Neither synchronization object can be copied after initialization.
// Only the owning translator can write shader fields before publication.
// The registry protects share_next and the pipeline lock protects variants,
// references, translation status and the translation diagnostic.
#[repr(C)]
pub(crate) struct PipelineStorage {
    pub(crate) prefix: PipelinePrefix,
    pub(super) cacheable: bool,
    pub(super) digest: [u8; 32],
    pub(crate) color: [Color; 8],
    pub(crate) rt_fmt: [u32; 8],
    pub(crate) nrt: u32,
    pub(crate) samples: u32,
    pub(crate) ms: Multisample,
    pub(crate) opengl: bool,
    pub(crate) has_sample_mask: bool,
    pub(crate) sample_mask: u8,
    pub(crate) sample_coverage: f32,
    pub(super) topology_class: u8,
    pub(crate) nattrs: u32,
    pub(super) attr_loc: [u8; 16],
    pub(crate) attr_type: [u8; 16],
    pub(crate) attr_comps: [u8; 16],
    pub(crate) attr_buf: [u8; 16],
    pub(crate) attr_off: [u32; 16],
    pub(crate) layout: [VertexLayout; 31],
    lock: Mutex,
    cond: Condition,
    pub(super) variants: *mut c_void,
    pub(super) nvariants: u32,
    pub(super) field: Fields,
    pub(super) nfields: u32,
    pub(super) nvalue_variants: u32,
    pub(super) wanted: [Wanted; 8],
    pub(super) refs: References,
    pub(super) xlate: c_int,
    pub(super) runner: Runner,
    pub(super) ddesc: *mut Descriptor,
    pub(super) dconst: [Constants; 2],
    pub(super) dname: Names,
    pub(super) xlate_err: [c_char; 256],
    pub(super) share_key: OwnedKey,
    pub(super) share_next: *mut c_void,
}

const _: () = {
    assert!(size_of::<Multisample>() == 55 && align_of::<Multisample>() == 1);
    assert!(offset_of!(Multisample, msaa) == 0 && offset_of!(Multisample, alpha_to_coverage) == 1);
    assert!(offset_of!(Multisample, alpha_to_one) == 2 && offset_of!(Multisample, points) == 3);
    assert!(offset_of!(Multisample, clip_distances) == 4 && offset_of!(Multisample, logic_op) == 5);
    assert!(offset_of!(Multisample, software_blend) == 6 && offset_of!(Multisample, blend) == 7);
    const CONDITION: usize = 2592 + MUTEX_WORDS * 8;
    assert!(size_of::<PipelineStorage>() == CONDITION + 5576 && align_of::<PipelineStorage>() == 8);
    assert!(offset_of!(PipelineStorage, prefix) == 0);
    assert!(offset_of!(PipelineStorage, cacheable) == 1848);
    assert!(offset_of!(PipelineStorage, digest) == 1849);
    assert!(offset_of!(PipelineStorage, color) == 1884);
    assert!(offset_of!(PipelineStorage, rt_fmt) == 1980);
    assert!(offset_of!(PipelineStorage, nrt) == 2012);
    assert!(offset_of!(PipelineStorage, samples) == 2016);
    assert!(offset_of!(PipelineStorage, ms) == 2020);
    assert!(offset_of!(PipelineStorage, opengl) == 2075);
    assert!(offset_of!(PipelineStorage, has_sample_mask) == 2076);
    assert!(offset_of!(PipelineStorage, sample_mask) == 2077);
    assert!(offset_of!(PipelineStorage, sample_coverage) == 2080);
    assert!(offset_of!(PipelineStorage, topology_class) == 2084);
    assert!(offset_of!(PipelineStorage, nattrs) == 2088);
    assert!(offset_of!(PipelineStorage, attr_loc) == 2092);
    assert!(offset_of!(PipelineStorage, attr_type) == 2108);
    assert!(offset_of!(PipelineStorage, attr_comps) == 2124);
    assert!(offset_of!(PipelineStorage, attr_buf) == 2140);
    assert!(offset_of!(PipelineStorage, attr_off) == 2156);
    assert!(offset_of!(PipelineStorage, layout) == 2220);
    assert!(offset_of!(PipelineStorage, lock) == 2592);
    assert!(offset_of!(PipelineStorage, cond) == CONDITION);
    assert!(offset_of!(PipelineStorage, variants) == CONDITION + 48);
    assert!(offset_of!(PipelineStorage, nvariants) == CONDITION + 56);
    assert!(offset_of!(PipelineStorage, field) == CONDITION + 60);
    assert!(offset_of!(PipelineStorage, nfields) == CONDITION + 572);
    assert!(offset_of!(PipelineStorage, nvalue_variants) == CONDITION + 576);
    assert!(offset_of!(PipelineStorage, wanted) == CONDITION + 580);
    assert!(offset_of!(PipelineStorage, refs) == CONDITION + 868);
    assert!(offset_of!(PipelineStorage, xlate) == CONDITION + 880);
    assert!(offset_of!(PipelineStorage, runner) == CONDITION + 888);
    assert!(offset_of!(PipelineStorage, ddesc) == CONDITION + 896);
    assert!(offset_of!(PipelineStorage, dconst) == CONDITION + 904);
    assert!(offset_of!(PipelineStorage, dname) == CONDITION + 5032);
    assert!(offset_of!(PipelineStorage, xlate_err) == CONDITION + 5288);
    assert!(offset_of!(PipelineStorage, share_key) == CONDITION + 5544);
    assert!(offset_of!(PipelineStorage, share_next) == CONDITION + 5568);
};

// SAFETY: pthread.h declares the initializer and destructor pairs.
// The SDK checks the opaque storage sizes and alignment in compiler_abi.c.
// stdlib.h declares malloc. The descriptor allocation is released by free.
unsafe extern "C" {
    pub(crate) fn pthread_self() -> Runner;
    fn pthread_mutex_init(lock: *mut c_void, attributes: *const c_void) -> c_int;
    fn pthread_mutex_destroy(lock: *mut c_void) -> c_int;
    fn pthread_cond_init(condition: *mut c_void, attributes: *const c_void) -> c_int;
    fn pthread_cond_destroy(condition: *mut c_void) -> c_int;
    fn pthread_cond_broadcast(condition: *mut c_void) -> c_int;
    fn malloc(size: usize) -> *mut c_void;
}

impl PipelineStorage {
    /// # Safety
    /// Retain the pipeline or hold the registry lock. The calling thread
    /// must not hold the pipeline lock and must release it exactly once.
    pub(super) unsafe fn lock(pipeline: *mut c_void) -> *mut Self {
        let p = pipeline.cast::<Self>();
        // SAFETY: Pthreads initialized this mutex at its permanent address.
        unsafe { startup::pthread_mutex_lock((&raw mut (*p).lock).cast()) };
        p
    }

    /// # Safety
    /// Hold the pipeline mutex. All access to protected fields and any
    /// borrows into those fields must end before this thread releases it.
    pub(super) unsafe fn unlock(pipeline: *mut c_void) {
        let p = pipeline.cast::<Self>();
        // SAFETY: The caller owns this live mutex and is done with its data.
        unsafe { startup::pthread_mutex_unlock((&raw mut (*p).lock).cast()) };
    }

    /// # Safety
    /// Hold the pipeline mutex with a live runner and no outstanding
    /// borrows into the locked fields. Re-read their state after wakeup.
    pub(super) unsafe fn wait(pipeline: *mut c_void, runner: Runner) {
        let p = pipeline.cast::<Self>();
        // SAFETY: The retained pipeline pins both synchronization objects
        // throughout the temporary unlock inside pthread_cond_wait.
        unsafe {
            super::thread::wait(
                runner,
                (&raw mut (*p).cond).cast(),
                (&raw mut (*p).lock).cast(),
            )
        };
    }

    /// # Safety
    /// Hold the pipeline mutex over the update and this broadcast.
    pub(super) unsafe fn notify(pipeline: *mut c_void) {
        let p = pipeline.cast::<Self>();
        // SAFETY: A retained pipeline owns its condition variable in place.
        unsafe { pthread_cond_broadcast((&raw mut (*p).cond).cast()) };
    }

    /// # Safety
    /// Hold the retained pipeline's mutex while reading the published state.
    pub(super) unsafe fn translation(p: *const Self) -> Translation {
        // SAFETY: The mutex protects all transitions between the five
        // translation states, including after a cancelled job.
        match unsafe { (*p).xlate } {
            0 => Translation::Done,
            1 => Translation::Pending,
            2 => Translation::Queued,
            3 => Translation::Running,
            4 => Translation::Failed,
            _ => unreachable!("unknown pipeline translation state"),
        }
    }

    /// # Safety
    /// Keep the selected descriptor live and its active stage names
    /// terminated. Transfer any returned pipeline to the creator.
    pub(super) unsafe fn allocate(
        descriptor: *const Descriptor,
        samples: &Samples,
        fragment: *const c_char,
    ) -> *mut c_void {
        // SAFETY: All fields allow zero bits. The pipeline remains at this
        // address through its final pthread destructor and release.
        let p = unsafe { calloc(1, size_of::<Self>()).cast::<Self>() };
        if !p.is_null() {
            // SAFETY: The fresh pipeline is private to this creator. Both
            // string arguments remain valid for the entire formatted copy.
            unsafe {
                let d = &*descriptor;
                snprintf(
                    (&raw mut (*p).prefix.name).cast(),
                    size_of::<[c_char; 160]>(),
                    c"%s+%s".as_ptr(),
                    d.vs_name,
                    fragment,
                );
                pthread_mutex_init((&raw mut (*p).lock).cast(), ptr::null());
                pthread_cond_init((&raw mut (*p).cond).cast(), ptr::null());
                (*p).samples = samples.count.into();
                (*p).ms.msaa = samples.msaa;
                (*p).topology_class = d.topology_class;
                (*p).ms.alpha_to_coverage = samples.coverage;
                (*p).ms.alpha_to_one = d.state.alpha_to_one != 0;
                (*p).ms.logic_op = d.state.logic_op;
                (*p).opengl = d.state.opengl != 0;
                (*p).has_sample_mask = samples.mask;
                (*p).sample_mask = d.state.sample_mask;
                (*p).sample_coverage = d.state.sample_coverage;
                (*p).refs = References::default().update(ReferenceEvent::Create);
            }
        }
        p.cast()
    }

    /// # Safety
    /// Supply the private fresh pipeline and its validated color plan.
    pub(super) unsafe fn set_colors(
        p: *mut Self,
        descriptor: *const Descriptor,
        colors: &ColorPlan,
    ) {
        // SAFETY: Pipeline and descriptor are disjoint. Preserve the entire
        // vertex layout table, including unused entries and native padding.
        unsafe {
            (*p).nrt = colors.count.into();
            (*p).ms.software_blend = colors.software;
            (*p).color = colors.colors;
            (*p).rt_fmt = colors.formats;
            (*p).ms.blend = colors.blends;
            ptr::copy_nonoverlapping(
                &raw const (*descriptor).state.layout,
                &raw mut (*p).layout,
                1,
            );
        }
    }

    /// # Safety
    /// The unpublished deferred pipeline must have no retained descriptor.
    pub(super) unsafe fn reserve(p: *mut Self) -> *mut Descriptor {
        // SAFETY: The creator fills the descriptor before publication.
        // The pipeline owns the allocation until the last reference.
        unsafe {
            (*p).ddesc = malloc(size_of::<Descriptor>()).cast();
            (*p).ddesc
        }
    }

    /// # Safety
    /// Hold the device lock and own the last reference. Complete all GPU
    /// work and release every variant before retiring this pipeline.
    pub(super) unsafe fn dispose(p: *mut Self) {
        // SAFETY: No live worker or registry entry can reach this pipeline.
        // All shader slots and blobs are zeroed or owned by these stages.
        unsafe {
            ralloc_free((*p).prefix.vs.template);
            ralloc_free((*p).prefix.fs.template);
            (*p).prefix.vs.packed.finish();
            (*p).prefix.fs.packed.finish();
            free((*p).ddesc.cast());
            release_key((&raw const (*p).share_key).read());
            pthread_cond_destroy((&raw mut (*p).cond).cast());
            pthread_mutex_destroy((&raw mut (*p).lock).cast());
            free(p.cast());
        }
    }
}

#[cfg(native_mip_cache)]
pub(crate) fn check_joining() {
    use super::lifetime::can_join;

    // SAFETY: The fixture owns all fields exclusively between admission
    // queries. Only the real pipeline mutex is used. No worker is started.
    unsafe {
        let raw = calloc(1, size_of::<PipelineStorage>());
        assert!(!raw.is_null());
        let p = raw.cast::<PipelineStorage>();
        let mutex = (&raw mut (*p).lock).cast();
        pthread_mutex_init(mutex, ptr::null());
        *(*p).prefix.vs.read_only.get_mut() = true;
        *(*p).prefix.fs.read_only.get_mut() = true;
        (*p).xlate = 0; // RP_X_DONE
        assert!(!can_join(raw));
        (*p).prefix.fixed = true;
        assert!(can_join(raw));
        (*p).prefix.fs.tex_mask = 8;
        assert!(!can_join(raw));
        (*p).prefix.fs.tex_mask = 0;
        (*p).prefix.vs.tex_mask = 1;
        assert!(!can_join(raw));
        (*p).prefix.vs.tex_mask = 0;
        *(*p).prefix.fs.read_only.get_mut() = false;
        assert!(!can_join(raw));
        *(*p).prefix.fs.read_only.get_mut() = true;
        (*p).xlate = 1; // RP_X_PENDING
        assert!(!can_join(raw));
        pthread_mutex_destroy(mutex);
        free(raw);
    }
}

#[cfg(all(native_pipeline_test, feature = "comparison"))]
pub(crate) struct TranslationSlots {
    pub(crate) lock: *mut c_void,
    pub(crate) condition: *mut c_void,
    pub(crate) state: *const c_int,
    pub(crate) error: *const c_char,
}

#[cfg(all(native_pipeline_test, feature = "comparison"))]
/// # Safety
/// Keep the pipeline live until the last unlock. Read state and diagnostics
/// only with its mutex held.
pub(crate) unsafe fn translation_slots(pipeline: *mut c_void) -> TranslationSlots {
    let p = pipeline.cast::<PipelineStorage>();
    // SAFETY: Borrow only raw pointers to the live synchronization objects
    // and published fields. Translation can still be running on a worker.
    unsafe {
        TranslationSlots {
            lock: (&raw mut (*p).lock).cast(),
            condition: (&raw mut (*p).cond).cast(),
            state: &raw const (*p).xlate,
            error: (&raw const (*p).xlate_err).cast(),
        }
    }
}
