//! The C software decoder comparison uses these four ownership operations.
use super::*;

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
/// The caller lends immutable sample bytes and balances the returned
/// reference with kept_release.
// SAFETY: The result is the native flexible-array allocation described by kept.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_new(data: *const u8, size: usize, length: u32) -> *mut Kept {
    // SAFETY: The fixture provides the complete sample for the duration of the call.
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
