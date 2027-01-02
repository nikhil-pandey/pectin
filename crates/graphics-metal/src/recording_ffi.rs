//! Recorder storage belongs to the Objective-C object. Its lists use the
//! native allocator so allocation failures remain recoverable during capture.
#![allow(
    unsafe_code,
    reason = "NSInvocation messages and fallible libSystem storage"
)]

mod bytes;
mod commands;
mod events;
mod inline;
mod queue;
mod resources;

use crate::objc::{self, Object};
use crate::recording;
use core::ffi::{CStr, c_char};
use core::mem::offset_of;
use core::{ptr, slice};

type Message = *const c_char;

#[repr(C)]
#[derive(Default)]
struct List<T = Object> {
    items: *mut T,
    count: usize,
    capacity: usize,
}

#[repr(C)]
#[derive(Default)]
struct Recording {
    calls: List,
    memory: List,
    objects: List,
    segments: *mut usize,
    segment_count: usize,
}

#[repr(C)]
struct Child {
    recording: *const Recording,
    error: Message,
    ended: bool,
}

#[repr(C)]
struct Ops {
    pointer: unsafe extern "C" fn(Object, Object, usize) -> Object,
    count: unsafe extern "C" fn(Object, usize, bool) -> usize,
    replace: unsafe extern "C" fn(Object, usize, Object),
    prepare: unsafe extern "C" fn(Object),
    child: unsafe extern "C" fn(Object) -> Child,
}

#[repr(C)]
#[derive(Default)]
struct Batch {
    calls: *const Object,
    count: usize,
    resets: usize,
}

const _: () = {
    assert!(size_of::<List>() == 24 && align_of::<List>() == 8);
    assert!(offset_of!(List, items) == 0 && offset_of!(List, count) == 8);
    assert!(offset_of!(List, capacity) == 16);
    assert!(size_of::<Recording>() == 88 && align_of::<Recording>() == 8);
    assert!(offset_of!(Recording, calls) == 0 && offset_of!(Recording, memory) == 24);
    assert!(offset_of!(Recording, objects) == 48 && offset_of!(Recording, segments) == 72);
    assert!(offset_of!(Recording, segment_count) == 80);
    assert!(size_of::<Child>() == 24 && align_of::<Child>() == 8);
    assert!(offset_of!(Child, recording) == 0 && offset_of!(Child, error) == 8);
    assert!(offset_of!(Child, ended) == 16);
    assert!(size_of::<Ops>() == 40 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, pointer) == 0 && offset_of!(Ops, count) == 8);
    assert!(offset_of!(Ops, replace) == 16 && offset_of!(Ops, prepare) == 24);
    assert!(offset_of!(Ops, child) == 32);
    assert!(size_of::<recording::Cursor>() == 16 && align_of::<recording::Cursor>() == 8);
    assert!(
        offset_of!(recording::Cursor, call) == 0 && offset_of!(recording::Cursor, segment) == 8
    );
    assert!(size_of::<Batch>() == 24 && align_of::<Batch>() == 8);
    assert!(offset_of!(Batch, calls) == 0 && offset_of!(Batch, count) == 8);
    assert!(offset_of!(Batch, resets) == 16);
};

// SAFETY: These are libSystem's ordinary allocator signatures.
unsafe extern "C" {
    fn malloc(bytes: usize) -> Object;
    fn calloc(count: usize, bytes: usize) -> Object;
    fn realloc(memory: Object, bytes: usize) -> Object;
    fn free(memory: Object);
}

impl<T: Copy> List<T> {
    fn items(&self) -> &[T] {
        if self.count == 0 {
            return &[];
        }
        // SAFETY: append initializes each counted slot. The owner keeps
        // the allocation stable and immutable throughout this loan.
        unsafe { slice::from_raw_parts(self.items, self.count) }
    }

    fn append(&mut self, initial: usize, value: impl FnOnce() -> T) -> bool {
        const {
            assert!(size_of::<T>() >= size_of::<Object>());
            assert!(align_of::<T>() <= align_of::<Object>());
        }
        if self.count == self.capacity {
            // Existing allocations fit in isize::MAX bytes, so doubling
            // the slot count cannot overflow before checking the new size.
            let capacity = match self.capacity {
                0 => initial,
                previous => previous * 2,
            };
            if capacity == 0 || capacity > isize::MAX as usize / size_of::<T>() {
                return false;
            }
            // SAFETY: Each list starts null and only this method reallocates
            // it. Failure leaves the previous allocation intact.
            let items = unsafe { realloc(self.items.cast(), capacity * size_of::<T>()) };
            if items.is_null() {
                return false;
            }
            self.items = items.cast();
            self.capacity = capacity;
        }
        // Only take a reference once its destination is reserved.
        let value = value();
        // SAFETY: The next slot is in the exclusive, aligned allocation.
        unsafe { self.items.add(self.count).write(value) };
        self.count += 1;
        true
    }
}

impl List {
    /// # Safety
    /// Lend a live object and synchronous retain message. Its result must
    /// be suitable for a single release by this recorder.
    unsafe fn keep(&mut self, object: Object) -> bool {
        // SAFETY: The owner holds the input through this retain.
        self.append(32, || unsafe { objc::retain(object) })
    }
}

/// # Safety
/// Supply a zero-initialized or previously captured private recording, its
/// synchronous, non-reentrant operations, a live invocation and matching
/// signature, selector and count. Pointer arguments must lend their named
/// arrays for copying, with live or nil objects in object arrays. Supply a
/// disjoint initialized index for a diagnostic. Call dispose even on error.
// SAFETY: Unique recording.h entry, called during forwardInvocation:.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_capture(
    recording: &mut Recording,
    ops: &Ops,
    signature: Object,
    invocation: Object,
    name: Message,
    arguments: usize,
    index: &mut usize,
) -> Message {
    const MEMORY: &CStr = c"deferred command buffer: out of memory";
    // SAFETY: The selector name stays immutable through recording.
    let name = unsafe { CStr::from_ptr(name) }.to_bytes();
    for i in 2..arguments {
        // SAFETY: The adapter only fetches an argument of pointer type.
        let source = unsafe { (ops.pointer)(signature, invocation, i) };
        if source.is_null() {
            continue;
        }
        let plan = recording::copy(name, i, arguments, |field, range| {
            // SAFETY: The selector identifies an in-range NSUInteger or NSRange.
            unsafe { (ops.count)(invocation, field, range) }
        });
        let plan = match plan {
            Ok(plan) => plan,
            Err(recording::Error::Unsupported) => {
                *index = i - 2;
                return c"".as_ptr();
            }
            Err(recording::Error::TooLarge) => {
                return c"deferred command buffer: argument too large".as_ptr();
            }
        };
        if plan.bytes > isize::MAX as usize {
            return MEMORY.as_ptr();
        }
        // SAFETY: Non-null, zero-length arguments receive a distinct byte.
        let copy = unsafe { malloc(plan.bytes.max(1)) };
        if copy.is_null() || !recording.memory.append(32, || copy) {
            // SAFETY: NULL or a new allocation that never entered the list.
            unsafe { free(copy) };
            return MEMORY.as_ptr();
        }
        // SAFETY: The request lends this many bytes and the new allocation
        // is disjoint. Copy raw storage, including any uninitialized padding.
        unsafe { ptr::copy_nonoverlapping(source.cast::<u8>(), copy.cast(), plan.bytes) };
        for k in 0..plan.objects {
            // SAFETY: Only object arrays have nonzero object counts. The
            // copy is malloc-aligned and contains every requested pointer.
            let object = unsafe { copy.cast::<Object>().add(k).read() };
            // SAFETY: Keep each live object once per occurrence. Previously
            // retained objects and copies remain owned even on a later error.
            if !object.is_null() && !unsafe { recording.objects.keep(object) } {
                return MEMORY.as_ptr();
            }
        }
        // SAFETY: The copy remains live until after invocation release.
        unsafe { (ops.replace)(invocation, i, copy) };
    }
    // SAFETY: Detach the recorder target before retaining arguments, so
    // the recorded invocation cannot keep its owning recorder alive.
    unsafe { (ops.prepare)(invocation) };
    // SAFETY: The invocation remains live through the final retain.
    if unsafe { recording.calls.keep(invocation) } {
        ptr::null()
    } else {
        MEMORY.as_ptr()
    }
}

/// # Safety
/// Lend a new empty destination, an initialized index and count stable
/// sub-encoder references in creation order. Non-null children and the
/// optional tail must retain their recordings and terminated errors through
/// the call and diagnostic read. No callback may reenter or unwind.
// SAFETY: Unique recording.h entry, called after closing the parallel encoder.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_merge(
    destination: &mut Recording,
    ops: &Ops,
    children: *const Object,
    count: usize,
    tail: Object,
    failed: bool,
    index: &mut usize,
) -> Message {
    const MEMORY: &CStr = c"parallel render encoder: out of memory";
    // SAFETY: The segment table reserves one offset per sub-encoder,
    // including empty ones. Its lifetime ends in dispose.
    destination.segments = unsafe { calloc(count.max(1), size_of::<usize>()) }.cast();
    if destination.segments.is_null() {
        return MEMORY.as_ptr();
    }
    if failed {
        return ptr::null();
    }
    for k in 0..=count {
        let child = if k == count {
            tail
        } else {
            // SAFETY: The parallel encoder retains all count children.
            unsafe { children.add(k).read() }
        };
        if child.is_null() {
            continue;
        }
        // SAFETY: The immutable projection lives through the merge.
        let source = unsafe { (ops.child)(child) };
        if !source.error.is_null() {
            return source.error;
        }
        if k < count {
            if !source.ended {
                *index = k;
                return c"".as_ptr();
            }
            // SAFETY: At most one offset per child. Tail store actions
            // follow all children and never begin an additional segment.
            unsafe {
                destination
                    .segments
                    .add(destination.segment_count)
                    .write(destination.calls.count)
            };
            destination.segment_count += 1;
        }
        // SAFETY: The child owns its copies. Retain it before retaining
        // any invocation whose pointer arguments refer into those copies.
        if !unsafe { destination.objects.keep(child) } {
            return MEMORY.as_ptr();
        }
        // SAFETY: The newly retained child owns this immutable list.
        let calls = unsafe { (*source.recording).calls.items() };
        for &call in calls {
            // SAFETY: The child holds the invocation through this retain.
            if !unsafe { destination.calls.keep(call) } {
                return MEMORY.as_ptr();
            }
        }
    }
    ptr::null()
}

/// # Safety
/// Keep the retained recording immutable until all batches have run. Supply
/// a separate zero-initialized cursor and reuse it for just this recording.
/// A nonempty result borrows the call array, without taking any references.
// SAFETY: Unique recording.h entry for parallel and deferred replay.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_replay(
    recording: &Recording,
    cursor: &mut recording::Cursor,
    render: bool,
) -> Batch {
    let segments = if recording.segment_count == 0 {
        &[]
    } else {
        // SAFETY: Only merge emits offsets, all initialized before publication.
        unsafe { slice::from_raw_parts(recording.segments, recording.segment_count) }
    };
    let calls = recording.calls.items();
    let Some((range, resets)) = cursor.batch(calls.len(), segments, render) else {
        return Batch::default();
    };
    let batch = &calls[range];
    Batch {
        calls: batch.as_ptr(),
        count: batch.len(),
        resets,
    }
}

/// # Safety
/// Surrender the encoder's recording after replay ends. Nothing may
/// access its lists or invoke the recorded calls after this point.
// SAFETY: Unique recording.h entry at the end of recorder deallocation.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_dispose(recording: *mut Recording) {
    // SAFETY: Detach first. Releasing a child encoder can recursively
    // enter this destructor with its own distinct recording.
    let owned = unsafe { recording.replace(Recording::default()) };
    // SAFETY: Each entry owns one reference. Invocations may use both
    // the retained arguments and the byte copies until they are released.
    unsafe {
        release_objects(owned.calls.items, owned.calls.count);
        release_objects(owned.objects.items, owned.objects.count);
    }
    for &copy in owned.memory.items() {
        // SAFETY: No invocation can use these distinct malloc blocks now.
        unsafe { free(copy) };
    }
    // SAFETY: The detached lists and offset table are disjoint libSystem
    // allocations or null. No list borrow or reference remains.
    unsafe {
        free(owned.calls.items.cast());
        free(owned.objects.items.cast());
        free(owned.memory.items.cast());
        free(owned.segments.cast());
    }
}

/// # Safety
/// Surrender count references in order. Keep the array live until the
/// final release returns. Callers free each allocation separately.
unsafe fn release_objects(objects: *const Object, count: usize) {
    for i in 0..count {
        // SAFETY: No outstanding slice borrows cross a possible deallocation.
        unsafe { objc::release(objects.add(i).read()) };
    }
}
