//! Compute template publication and the per-pipeline variant cache.
//! Native code retains Mesa shaders and stable, individually allocated records.
use super::{MAX_COARSENED_GROUP, MAX_GROUP, Usage, image_end};
use core::sync::atomic::{AtomicI32, Ordering};

#[repr(C)]
pub(crate) struct Properties {
    pub(crate) advertised: u32,
    pub(crate) capacity: u32,
    pub(crate) reported: u32,
    pub(crate) execution_width: u32,
    pub(crate) imageblock: usize,
}

pub(crate) fn properties(
    usage: Option<&Usage>,
    pixel_bytes: u32,
    requested: usize,
    width: usize,
    height: usize,
) -> Properties {
    // The C pipeline API defaults to a single hardware group for a null
    // pipeline. Metal also queries built-in kernels that have no AIR template.
    let (advertised, capacity, execution_width, imageblock) = match usage {
        Some(usage) => (
            usage.thread_limit(true),
            usage.thread_limit(false),
            16,
            // The native ~15u alignment mask clears the high 32 bits even
            // for NSUInteger dimensions. Dispatch uses the same byte layout.
            image_end(0, width as u32, height as u32, pixel_bytes) as usize,
        ),
        None => (
            MAX_GROUP,
            MAX_GROUP,
            32,
            width.wrapping_mul(height).wrapping_mul(8),
        ),
    };
    let reported = match (usage, requested) {
        (None, 0) => MAX_COARSENED_GROUP,
        (None, limit) => limit.min(MAX_COARSENED_GROUP as usize) as u32,
        (Some(_), 0) => advertised,
        (Some(_), limit) => limit.min(capacity as usize) as u32,
    };
    Properties {
        advertised,
        capacity,
        reported,
        execution_width,
        imageblock,
    }
}

// Count each requested, eligible dump, even when exclusive creation fails.
pub(crate) fn dump_serial(name: &[u8]) -> Option<i32> {
    static SERIAL: AtomicI32 = AtomicI32::new(0);
    (!name.contains(&b'/')).then(|| SERIAL.fetch_add(1, Ordering::Relaxed))
}

#[repr(u8)]
pub(crate) enum Create {
    NoBackend,
    Dump,
    Allocate,
    Translate,
    IsKernel,
    WrongStage,
    ReleaseShader,
    Free,
    Scan,
    PrintShader,
    Log,
}

pub(crate) fn create(ready: bool, mut perform: impl FnMut(Create) -> bool) -> bool {
    use Create::*;
    if !ready {
        perform(NoBackend);
        return false;
    }
    perform(Dump);
    if !perform(Allocate) {
        return false;
    }
    if !perform(Translate) {
        perform(Free);
        return false;
    }
    if !perform(IsKernel) {
        perform(WrongStage);
        perform(ReleaseShader);
        perform(Free);
        return false;
    }
    // Scanning reports whether the kernel has a barrier in a loop.
    if perform(Scan) {
        perform(PrintShader);
    }
    perform(Log);
    true
}

// variant_key is a padding-free native record. Preserve the complete byte
// comparison, including the explicit reserved bytes in the sampler keys.
pub(crate) type Key = [u8; 560];

#[repr(u8)]
pub(crate) enum Cache {
    PreviousFailure,
    Insert,
    Lower,
    Discard,
    HasShared,
    Pack,
    Compile,
    #[cfg(feature = "comparison")]
    Destroy,
    #[cfg(feature = "comparison")]
    Free,
}

pub(crate) fn request<'a>(
    key: &Key,
    count: u32,
    mut next: impl FnMut() -> Option<(&'a Key, bool)>,
    mut perform: impl FnMut(Cache, u32) -> bool,
    prepare: impl FnOnce() -> bool,
) -> bool {
    use Cache::*;
    while let Some((candidate, compiled)) = next() {
        if candidate == key {
            if !compiled {
                perform(PreviousFailure, 0);
            }
            return compiled;
        }
    }

    // Insert before lowering. A failed variant stays in the cache so the
    // next lookup reports the previous failure without retrying compilation.
    if !perform(Insert, count.wrapping_add(1)) {
        return false;
    }
    if !perform(Lower, 0) || !prepare() {
        perform(Discard, 0);
        return false;
    }
    if perform(HasShared, 0) {
        perform(Pack, 0);
    }
    // mf_compute_compile consumes its NIR clone on both success and failure.
    perform(Compile, 0)
}

pub(crate) fn release<Entry, Program>(
    mut next: impl FnMut() -> Option<(Entry, Program, bool)>,
    mut destroy: impl FnMut(Program),
    mut free: impl FnMut(Entry),
) {
    // Advancing the cursor saves the successor before freeing the record.
    while let Some((entry, program, compiled)) = next() {
        if compiled {
            destroy(program);
        }
        free(entry);
    }
}
