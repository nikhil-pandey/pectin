//! Own intrusive samples and immutable parameter snapshots shared with the software decoder.
#![allow(
    unsafe_code,
    reason = "Shared references to variable-size sample and parameter allocations"
)]

#[cfg(test)]
#[path = "comparison/kept.rs"]
mod comparison;
#[path = "engine_samples.rs"]
pub(crate) mod engine_samples;
#[path = "software_ffi.rs"]
pub(crate) mod software_ffi;
#[cfg(test)]
pub(crate) mod tests;

use crate::kept::{self, Entry, MAX_SETS};
use crate::platform::CFRelease;
use crate::sample_abi::{Kept, Sets};
use core::ffi::c_void;
use core::mem::{ManuallyDrop, align_of, offset_of, size_of};
use core::ptr::{self, null_mut};
use core::slice;
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

// Retaining must never wrap the C count. Safe Rust can forget a handle,
// so even a bounded replay list cannot prove that the count stays small.
fn retain_reference(refs: &AtomicU32) {
    refs.try_update(SeqCst, SeqCst, |count| count.checked_add(1))
        .expect("HEVC reference count overflow");
}

// SAFETY: malloc owns both flexible arrays. The software decoder stores a
// retained CVImageBufferRef in the image field until consumed or released.
unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
}

#[repr(C)]
#[derive(Default)]
pub(super) struct List {
    first: *mut Kept,
    last: *mut Kept,
    cra: *mut Kept,
    pub bytes: usize,
    pub lost: bool,
}

// Preserve the original list layout and replay accounting.
const _: () = {
    assert!(size_of::<List>() == 40 && align_of::<List>() == 8);
    assert!(offset_of!(List, first) == 0);
    assert!(offset_of!(List, last) == 8);
    assert!(offset_of!(List, cra) == 16);
    assert!(offset_of!(List, bytes) == 24);
    assert!(offset_of!(List, lost) == 32);
};

fn allocate<T>(payload: usize) -> *mut T {
    let Some(total) = size_of::<T>().checked_add(payload) else {
        return null_mut();
    };
    if total > isize::MAX as usize {
        return null_mut();
    }
    // SAFETY: malloc provides sufficient alignment for the two C headers. Only the
    // header needs clearing, since the caller copies every payload byte.
    unsafe {
        let raw = malloc(total);
        if !raw.is_null() {
            raw.write_bytes(0, size_of::<T>());
        }
        raw.cast()
    }
}

/// # Safety
/// Nonempty inputs must be readable, initialized and immutable for the borrow.
#[cfg(test)]
pub(crate) unsafe fn input<'a>(data: *const u8, size: usize) -> Option<&'a [u8]> {
    if size == 0 {
        return Some(&[]);
    }
    if data.is_null() || size > isize::MAX as usize {
        return None;
    }
    // SAFETY: The caller supplies a single live buffer for these bytes.
    Some(unsafe { slice::from_raw_parts(data, size) })
}

/// # Safety
/// Return a single reference or null for an empty snapshot.
unsafe fn release_sets(sets: *mut Sets) {
    // SAFETY: The transferred reference keeps the aligned atomic alive.
    // Only the last owner frees the storage.
    if !sets.is_null() && unsafe { (*sets).refs.fetch_sub(1, SeqCst) } == 1 {
        // SAFETY: This was the last reference to a malloc allocation.
        unsafe { free(sets.cast()) };
    }
}

fn make_sets(entries: &[Entry<'_>], layers: u32) -> *mut Sets {
    let Some(bytes) = entries
        .iter()
        .try_fold(0_usize, |sum, e| sum.checked_add(e.nal.len()))
    else {
        return null_mut();
    };
    let raw = allocate::<Sets>(bytes);
    if raw.is_null() {
        return raw;
    }
    // SAFETY: The fresh, zeroed header is valid for all fields. The exclusive
    // reference is confined to the header, and the payload starts immediately after.
    let (header, mut to) = unsafe { (&mut *raw, raw.add(1).cast::<u8>()) };
    header.refs = AtomicU32::new(1);
    header.layers = layers;
    let slots = header
        .key
        .iter_mut()
        .zip(&mut header.nal)
        .zip(&mut header.size);
    for (entry, ((key, nal), size)) in entries.iter().zip(slots) {
        if entry.nal.is_empty() {
            break;
        }
        *key = entry.key;
        *nal = to;
        *size = entry.nal.len();
        header.count += 1;
        // SAFETY: Each source is live and separate from this allocation. The checked
        // total above includes all copied lengths, including this entry.
        unsafe {
            ptr::copy_nonoverlapping(entry.nal.as_ptr(), to, *size);
            to = to.add(*size);
        }
    }
    raw
}

/// # Safety
/// The exclusive slot owns a reference to an immutable snapshot or is empty.
unsafe fn add_set(slot: &mut *mut Sets, nal: &[u8]) -> bool {
    let Some((key, mut layers)) = kept::identify(nal) else {
        return true;
    };
    let mut entries = [Entry::default(); MAX_SETS];
    // SAFETY: The slot owns a reference through make_sets. Only refs can change.
    if let Some(old) = unsafe { slot.as_ref() } {
        layers = layers.max(old.layers);
        for (i, entry) in entries.iter_mut().take(old.count as usize).enumerate() {
            entry.key = old.key[i];
            // SAFETY: make_sets stored each populated range inside this snapshot.
            entry.nal = unsafe { slice::from_raw_parts(old.nal[i], old.size[i]) };
        }
    }
    match kept::update(&mut entries, Entry { key, nal }) {
        Ok(false) => return true,
        Err(()) => return false,
        Ok(true) => {}
    }
    let new = make_sets(&entries, layers);
    if new.is_null() {
        return false;
    }
    // SAFETY: No borrowed bytes of the old snapshot are used after this point.
    unsafe { release_sets(*slot) };
    *slot = new;
    true
}

// Never borrow the whole header. The software decoder can update done, image,
// later and status concurrently while another owner reads immutable fields.
pub(super) struct Sample(*mut Kept);

impl Sample {
    fn new(data: &[u8], length: u32) -> Option<Self> {
        let size = data.len();
        let raw = allocate::<Kept>(size);
        if raw.is_null() {
            return None;
        }
        let flags = kept::inspect(data, length);
        // SAFETY: We exclusively own a zeroed header and exactly size bytes after it.
        // No callback can acquire this sample until the completed header is returned.
        unsafe {
            (*raw).refs = AtomicU32::new(1);
            (*raw).size = size;
            (*raw).length = length;
            (*raw).kind = flags.kind;
            (*raw).broken = flags.broken;
            (*raw).disposable = flags.disposable;
            (*raw).temporal = flags.temporal;
            (*raw).joins = flags.joins;
            ptr::copy_nonoverlapping(data.as_ptr(), raw.add(1).cast(), size);
        }
        Some(Self(raw))
    }

    fn into_raw(self) -> *mut Kept {
        ManuallyDrop::new(self).0
    }

    /// # Safety
    /// Hold a live reference through the increment.
    unsafe fn retain(sample: *mut Kept) -> Self {
        // SAFETY: The existing owner keeps the atomic alive during the increment.
        unsafe { retain_reference(&(*sample).refs) };
        Self(sample)
    }

    pub fn kind(&self) -> u32 {
        // SAFETY: The sample owns a reference and the kind is immutable.
        unsafe { (*self.0).kind }
    }

    pub fn reset(&self) -> bool {
        // SAFETY: The feeder initializes reset before handing off the sample.
        unsafe { (*self.0).reset }
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        let sample = self.0;
        // SAFETY: Only the atomic is accessed until exclusive ownership is established.
        if unsafe { (*sample).refs.fetch_sub(1, SeqCst) } != 1 {
            return;
        }
        // SAFETY: The last owner releases the snapshot and any image left by software decoding.
        unsafe {
            release_sets((*sample).sets);
            if !(*sample).image.is_null() {
                CFRelease((*sample).image);
            }
            free(sample.cast());
        }
    }
}

impl List {
    pub fn is_empty(&self) -> bool {
        self.first.is_null()
    }

    fn drop_until(&mut self, stop: *mut Kept) {
        while !self.first.is_null() && self.first != stop {
            let sample = Sample(self.first);
            // SAFETY: Each link owns one reference. The engine grants exclusive
            // access to links, independent of pending block and callback references.
            unsafe {
                self.first = (*sample.0).next;
                self.bytes -= size_of::<Kept>() + (*sample.0).size;
                (*sample.0).next = null_mut();
            }
        }
        if self.is_empty() {
            self.last = null_mut();
        }
        self.cra = null_mut();
    }

    pub fn clear(&mut self, lost: bool) {
        self.drop_until(null_mut());
        self.lost = lost;
    }

    pub fn drop_before_cra(&mut self) {
        if !self.cra.is_null() {
            self.drop_until(self.cra);
        }
    }

    pub fn push(&mut self, sample: Sample, cra: bool) {
        let raw = sample.into_raw();
        // SAFETY: The incoming sample transfers its reference to the list. Both
        // next fields are exclusively owned here. The old tail, if any, is live.
        unsafe {
            (*raw).next = null_mut();
            if self.last.is_null() {
                self.first = raw;
            } else {
                (*self.last).next = raw;
            }
            self.bytes += size_of::<Kept>() + (*raw).size;
        }
        self.last = raw;
        if cra && self.first != raw {
            self.cra = raw;
        }
    }
}
