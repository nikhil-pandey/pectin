//! Locked Metal heap operations. Only the span array uses fallible libSystem storage.
#![allow(
    unsafe_code,
    reason = "native/heap.h borrows the device's heap storage"
)]

use crate::heap::{self, Action, Buffer, Cache, Memory, Size, Span, Texture};
use core::ffi::c_void;
use core::mem::offset_of;
use core::{ptr, slice};

#[repr(C)]
struct Ranges {
    spans: *mut Span,
    count: usize,
    capacity: usize,
    used: usize,
}

const _: () = {
    assert!(size_of::<Span>() == 16 && align_of::<Span>() == 8);
    assert!(offset_of!(Span, offset) == 0 && offset_of!(Span, length) == 8);
    assert!(size_of::<Ranges>() == 32 && align_of::<Ranges>() == 8);
    assert!(offset_of!(Ranges, spans) == 0 && offset_of!(Ranges, count) == 8);
    assert!(offset_of!(Ranges, capacity) == 16 && offset_of!(Ranges, used) == 24);
    assert!(size_of::<Size>() == 16 && align_of::<Size>() == 8);
    assert!(offset_of!(Size, bytes) == 0 && offset_of!(Size, alignment) == 8);
    assert!(size_of::<Buffer>() == 24 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, offset) == 0 && offset_of!(Buffer, length) == 8);
    assert!(offset_of!(Buffer, address) == 16 && offset_of!(Buffer, valid) == 20);
    assert!(size_of::<Memory>() == 56 && align_of::<Memory>() == 8);
    assert!(offset_of!(Memory, bytes) == 0 && offset_of!(Memory, map) == 8);
    assert!(offset_of!(Memory, handle) == 16 && offset_of!(Memory, address) == 20);
    assert!(offset_of!(Memory, cpu_dirty) == 24 && offset_of!(Memory, needs_cpu_sync) == 25);
    assert!(offset_of!(Memory, width) == 28 && offset_of!(Memory, height) == 32);
    assert!(offset_of!(Memory, format) == 36 && offset_of!(Memory, generation) == 40);
    assert!(offset_of!(Memory, before) == 48);
    assert!(size_of::<Texture>() == 40 && align_of::<Texture>() == 8);
    assert!(offset_of!(Texture, bytes) == 0 && offset_of!(Texture, width) == 8);
    assert!(offset_of!(Texture, height) == 16 && offset_of!(Texture, format) == 24);
    assert!(offset_of!(Texture, levels) == 32 && size_of::<Action>() == 4);
    assert!(size_of::<Cache>() == 14376 && align_of::<Cache>() == 8);
    assert!(offset_of!(Cache, entries) == 0 && offset_of!(Cache, count) == 14336);
    assert!(offset_of!(Cache, bytes) == 14344 && offset_of!(Cache, used) == 14352);
    assert!(offset_of!(Cache, peak) == 14360 && offset_of!(Cache, last) == 14368);
};

// SAFETY: The device frees the same libSystem allocation at heap destruction.
unsafe extern "C" {
    fn realloc(memory: *mut c_void, bytes: usize) -> *mut c_void;
}

impl Ranges {
    // Start zeroed. The adapter lends the heap's only span allocation and
    // publishes the updated pointer and counts before releasing the lock.
    fn items(&self) -> &[Span] {
        if self.count == 0 {
            return &[];
        }
        // SAFETY: Only the initialized prefix is borrowed, ending before any growth.
        unsafe { slice::from_raw_parts(self.spans, self.count) }
    }

    fn insert(&mut self, index: usize, span: Span) -> bool {
        if self.count == self.capacity {
            let capacity = if self.capacity == 0 {
                16
            } else {
                self.capacity * 2
            };
            if capacity > isize::MAX as usize / size_of::<Span>() {
                return false;
            }
            // SAFETY: The old allocation is null or owned exclusively by this heap.
            // A failed growth preserves it. A successful one preserves its prefix.
            let storage = unsafe { realloc(self.spans.cast(), capacity * size_of::<Span>()) };
            if storage.is_null() {
                return false;
            }
            self.spans = storage.cast();
            self.capacity = capacity;
        }
        assert!(index <= self.count);
        // SAFETY: There is one spare element. The two ranges may overlap,
        // and writing the inserted span initializes the entire new prefix.
        unsafe {
            let slot = self.spans.add(index);
            ptr::copy(slot, slot.add(1), self.count - index);
            slot.write(span);
        }
        self.count += 1;
        self.used = self.used.wrapping_add(span.length);
        true
    }
}

/// # Safety
/// Lend a locked, zeroed or previously updated heap range table. Publish
/// all updates before unlocking. Only the owning heap may free its array.
// SAFETY: Unique native/heap.h reservation entry point.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_heap_reserve(
    ranges: &mut Ranges,
    size: usize,
    base: u32,
    length: usize,
    placed: bool,
    offset: usize,
) -> Buffer {
    let (buffer, insertion) = heap::reserve(ranges.items(), size, base, length, placed, offset);
    if let Some((index, span)) = insertion
        && !ranges.insert(index, span)
    {
        return Buffer::default();
    }
    buffer
}

/// # Safety
/// Same locked table and publication contract as pectin_metal_heap_reserve.
// SAFETY: Only an automatic heap releases a range.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_heap_release(ranges: &mut Ranges, offset: usize) {
    if let Some(index) = ranges.items().iter().position(|span| span.offset == offset) {
        // SAFETY: The successful lookup proves this initialized prefix is
        // nonempty. Its immutable loan has ended and the heap is locked.
        let spans = unsafe { slice::from_raw_parts_mut(ranges.spans, ranges.count) };
        ranges.used = ranges.used.wrapping_sub(spans[index].length);
        spans.copy_within(index + 1.., index);
        ranges.count -= 1;
    }
}

/// # Safety
/// Supply the locked heap's initialized table as for pectin_metal_heap_reserve.
// SAFETY: The native size query retains the lock throughout the search.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_heap_available(
    ranges: Ranges,
    size: usize,
    alignment: usize,
) -> usize {
    heap::available(ranges.items(), size, alignment)
}

// SAFETY: Both Metal sizing selectors copy only scalar dimensions.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_heap_size(texture: bool, width_or_length: usize, height: usize) -> Size {
    if texture {
        heap::texture_size(width_or_length, height)
    } else {
        heap::buffer_size(width_or_length)
    }
}

// SAFETY: A locked cache is exclusively borrowed from its zero-initialized
// heap. Acquiring returns the handle that preceded this allocation.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_heap_account(
    cache: &mut Cache,
    bytes: u64,
    handle: u32,
    acquire: bool,
) -> u32 {
    if acquire {
        cache.acquire(bytes, handle)
    } else {
        cache.used = cache.used.wrapping_sub(bytes);
        0
    }
}

/// # Safety
/// Lend the locked cache and a disjoint writable slot. Texture sizes are
/// bounded by the device's checked dimensions and maximum mip count.
// SAFETY: On a miss, the slot gives the size of the new allocation.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_heap_reuse(
    cache: &mut Cache,
    request: Texture,
    out: *mut Memory,
) -> bool {
    let (found, memory) = cache.reuse(request);
    // SAFETY: The exclusive result slot may be uninitialized.
    unsafe { out.write(memory) };
    found
}

/// # Safety
/// Lend the locked cache and one disjoint, writable eviction slot.
// SAFETY: The caller releases an evicted mapping only after unlocking.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_heap_keep(
    cache: &mut Cache,
    size: u64,
    memory: Memory,
    out: *mut Memory,
) -> Action {
    let (action, eviction) = cache.keep(size, memory);
    if let Some(old) = eviction {
        // SAFETY: Only Evict initializes the supplied slot.
        unsafe { out.write(old) };
    }
    action
}

/// # Safety
/// Lend the locked cache and a disjoint writable array of heap::ENTRIES slots.
// SAFETY: Transfer the active entries to the caller for unlocked GPU release.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_heap_drain(cache: &mut Cache, out: *mut Memory) -> usize {
    let entries = cache.drain();
    // SAFETY: The active prefix fits the caller's equally sized array.
    unsafe { ptr::copy_nonoverlapping(entries.as_ptr(), out, entries.len()) };
    entries.len()
}
