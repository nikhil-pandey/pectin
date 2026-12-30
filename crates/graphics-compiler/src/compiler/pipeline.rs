//! Compute template publication and the per-pipeline variant cache.
//! Native code retains Mesa shaders and stable, individually allocated records.
use core::sync::atomic::{AtomicI32, Ordering};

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
    Destroy,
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

pub(crate) fn release(
    mut next: impl FnMut() -> Option<bool>,
    mut perform: impl FnMut(Cache, u32) -> bool,
) {
    // Advancing the cursor saves the successor before freeing the record.
    while let Some(compiled) = next() {
        if compiled {
            perform(Cache::Destroy, 0);
        }
        perform(Cache::Free, 0);
    }
}
