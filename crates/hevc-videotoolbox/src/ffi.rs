//! Ownership and C layout for media/hevc/src/kept.h.
#![allow(
    unsafe_code,
    reason = "C owns intrusive links and references to variable-size allocations"
)]

#[path = "software_ffi.rs"]
mod software_ffi;

use crate::kept::{self, Entry, MAX_SETS};
use core::ffi::c_void;
use core::mem::{ManuallyDrop, align_of, offset_of, size_of};
use core::ptr::{self, null_mut};
use core::slice;
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

// SAFETY: The C allocator owns both flexible arrays. The engine links CoreFoundation
// and software.c stores a retained CVImageBufferRef in the image field.
unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
    fn CFRelease(image: *const c_void);
}

#[repr(C)]
struct Sets {
    refs: AtomicU32,
    count: u32,
    layers: u32,
    key: [u16; MAX_SETS],
    nal: [*const u8; MAX_SETS],
    size: [usize; MAX_SETS],
    data: [u8; 0],
}

#[repr(C)]
struct Kept {
    refs: AtomicU32,
    next: *mut Kept,
    number: u64,
    kind: u32,
    broken: bool,
    reset: bool,
    disposable: bool,
    temporal: u32,
    joins: bool,
    length: u32,
    sets: *mut Sets,
    width: u32,
    height: u32,
    depth: u32,
    full_range: u32,
    left: u32,
    top: u32,
    given: u64,
    done: bool,
    status: i32,
    image: *mut c_void,
    later: *mut Kept,
    size: usize,
    data: [u8; 0],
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

// Match the C assertions in tests/hevc/video_layout.c.
const _: () = {
    assert!(size_of::<Sets>() == 880 && align_of::<Sets>() == 8);
    assert!(offset_of!(Sets, refs) == 0);
    assert!(offset_of!(Sets, count) == 4);
    assert!(offset_of!(Sets, layers) == 8);
    assert!(offset_of!(Sets, key) == 12);
    assert!(offset_of!(Sets, nal) == 112);
    assert!(offset_of!(Sets, size) == 496);
    assert!(offset_of!(Sets, data) == 880);
    assert!(size_of::<Kept>() == 120 && align_of::<Kept>() == 8);
    assert!(offset_of!(Kept, refs) == 0);
    assert!(offset_of!(Kept, next) == 8);
    assert!(offset_of!(Kept, number) == 16);
    assert!(offset_of!(Kept, kind) == 24);
    assert!(offset_of!(Kept, broken) == 28);
    assert!(offset_of!(Kept, reset) == 29);
    assert!(offset_of!(Kept, disposable) == 30);
    assert!(offset_of!(Kept, temporal) == 32);
    assert!(offset_of!(Kept, joins) == 36);
    assert!(offset_of!(Kept, length) == 40);
    assert!(offset_of!(Kept, sets) == 48);
    assert!(offset_of!(Kept, width) == 56);
    assert!(offset_of!(Kept, height) == 60);
    assert!(offset_of!(Kept, depth) == 64);
    assert!(offset_of!(Kept, full_range) == 68);
    assert!(offset_of!(Kept, left) == 72);
    assert!(offset_of!(Kept, top) == 76);
    assert!(offset_of!(Kept, given) == 80);
    assert!(offset_of!(Kept, done) == 88);
    assert!(offset_of!(Kept, status) == 92);
    assert!(offset_of!(Kept, image) == 96);
    assert!(offset_of!(Kept, later) == 104);
    assert!(offset_of!(Kept, size) == 112);
    assert!(offset_of!(Kept, data) == 120);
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
unsafe fn input<'a>(data: *const u8, size: usize) -> Option<&'a [u8]> {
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
    // SAFETY: The transferred reference keeps the aligned atomic alive. The C engine
    // also increments this count atomically, and only its last owner frees storage.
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
/// The slot must be exclusive and either empty or own one live immutable set
/// snapshot. The NAL must remain readable until the new snapshot is copied.
// SAFETY: This matches the copy-on-write slot and return contract in kept.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_sets_add(slot: &mut *mut Sets, nal: *const u8, size: usize) -> bool {
    // SAFETY: The caller lends the complete NAL during this update.
    let Some(nal) = (unsafe { input(nal, size) }) else {
        return false;
    };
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
    unsafe { kept_sets_release(*slot) };
    *slot = new;
    true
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
    let raw = allocate::<Kept>(size);
    if raw.is_null() {
        return raw;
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
    raw
}

/// # Safety
/// The caller holds a live sample reference and must balance the added one.
// SAFETY: This is the non-null retained reference contract in kept.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_retain(sample: *mut Kept) -> *mut Kept {
    // SAFETY: The existing owner keeps the atomic alive during the increment.
    unsafe { (*sample).refs.fetch_add(1, SeqCst) };
    sample
}

/// # Safety
/// Transfer one live reference or null. Non-null sets and image fields must
/// carry their own retained references when the last sample owner releases it.
// SAFETY: This is the nullable release contract in kept.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn kept_release(sample: *mut Kept) {
    // SAFETY: Only the atomic is accessed until exclusive ownership is established.
    if sample.is_null() || unsafe { (*sample).refs.fetch_sub(1, SeqCst) } != 1 {
        return;
    }
    // SAFETY: We now own the last reference. engine.c retains the snapshot and
    // software.c retains the image until mhs_take clears it or we release it here.
    unsafe {
        kept_sets_release((*sample).sets);
        if !(*sample).image.is_null() {
            CFRelease((*sample).image);
        }
        free(sample.cast());
    }
}

// One reference transferred from the engine, never a borrow of the whole struct.
// software.c can concurrently update done, image, later and status.
pub(super) struct Sample(*mut Kept);

impl Sample {
    pub fn kind(&self) -> u32 {
        // SAFETY: The sample owns a reference and the kind is immutable.
        unsafe { (*self.0).kind }
    }

    pub fn reset(&self) -> bool {
        // SAFETY: engine.c initializes reset before handing off the sample.
        unsafe { (*self.0).reset }
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        // SAFETY: A sample not transferred to the list still owns its reference.
        unsafe { kept_release(self.0) };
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
        let raw = ManuallyDrop::new(sample).0;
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
