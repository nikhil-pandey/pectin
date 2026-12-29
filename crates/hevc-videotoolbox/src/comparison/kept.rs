//! Native kept.h workload and reference-engine adapters.
use super::*;

/// # Safety
/// The NAL must be readable and immutable for the call.
// SAFETY: This is the kept.h identifier entry point used by engine.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_set_id(nal: *const u8, size: usize) -> u32 {
    // SAFETY: The caller lends this NAL during identification.
    unsafe { input(nal, size) }
        .and_then(kept::identify)
        .map_or(255, |(key, _)| u32::from(key & 255))
}

/// # Safety
/// A non-null pointer must transfer one live reference from kept_sets_add.
// SAFETY: This matches the nullable release function in kept.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_sets_release(sets: *mut Sets) {
    // SAFETY: The caller returns its one reference.
    unsafe { release_sets(sets) };
}

/// # Safety
/// The slot must be exclusive and either empty or own one live immutable set
/// snapshot. The NAL must remain readable until the new snapshot is copied.
// SAFETY: This matches the copy-on-write slot and return contract in kept.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_sets_add(slot: &mut *mut Sets, nal: *const u8, size: usize) -> bool {
    // SAFETY: The caller lends the complete NAL during this update.
    let Some(nal) = (unsafe { input(nal, size) }) else {
        return false;
    };
    // SAFETY: The slot holds a single reference or null for an empty set.
    unsafe { add_set(slot, nal) }
}

/// # Safety
/// Supply a live sample, an exclusive initialized cursor, and two disjoint
/// writable output slots. Successful results borrow the sample's payload.
// SAFETY: This matches kept.h, including untouched outputs on error and end.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_next(
    sample: *const Kept,
    at: &mut usize,
    nal: *mut *const u8,
    size: *mut usize,
) -> i32 {
    // SAFETY: kept_new initialized the entire trailing allocation. Read only
    // immutable fields since software callbacks may be updating other fields.
    let (data, length) = unsafe {
        (
            slice::from_raw_parts(sample.add(1).cast(), (*sample).size),
            (*sample).length,
        )
    };
    match kept::next(data, length, at) {
        Ok(Some(bytes)) => {
            // SAFETY: The caller owns the output slots, which may be uninitialized.
            unsafe {
                nal.write(bytes.as_ptr());
                size.write(bytes.len());
            }
            1
        }
        Ok(None) => 0,
        Err(()) => -1,
    }
}

/// # Safety
/// The sample bytes must be readable and immutable for the call. Transfer the
/// returned reference to kept_add or balance it with kept_release.
// SAFETY: The result is the native flexible-array allocation described by kept.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_new(data: *const u8, size: usize, length: u32) -> *mut Kept {
    // SAFETY: The engine provides the complete sample for the duration of the call.
    let Some(data) = (unsafe { input(data, size) }) else {
        return null_mut();
    };
    Sample::new(data, length).map_or(null_mut(), Sample::into_raw)
}

/// # Safety
/// The caller holds a live sample reference and must balance the added one.
// SAFETY: This is the non-null retained reference contract in kept.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_retain(sample: *mut Kept) -> *mut Kept {
    // SAFETY: The caller keeps its original sample reference throughout the increment.
    unsafe { Sample::retain(sample).into_raw() }
}

/// # Safety
/// Transfer one live reference or null. Non-null sets and image fields must
/// carry their own retained references when the last sample owner releases it.
// SAFETY: This is the nullable release contract in kept.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_release(sample: *mut Kept) {
    if !sample.is_null() {
        drop(Sample(sample));
    }
}

/// # Safety
/// Supply an exclusively borrowed, zero-initialized or previously maintained
/// list and transfer a live sample reference whose next field is unlinked.
// SAFETY: engine.c serializes list changes and transfers the job's reference.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_add(list: &mut List, sample: *mut Kept) {
    kept::add(list, Sample(sample));
}

/// # Safety
/// Exclusively lend a zero-initialized or previously maintained list and links.
// SAFETY: The native list owns one reference per member as specified in kept.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_clear(list: &mut List) {
    list.clear(false);
}

/// # Safety
/// Exclusively lend a zero-initialized or previously maintained list and links.
// SAFETY: The native list owns one reference per member as specified in kept.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_lose(list: &mut List) {
    list.clear(true);
}
