//! Storage and SDK interfaces for the shader cache. The Metal slice is
//! no_std and cannot install a process-wide Rust allocator.
#![allow(unsafe_code, reason = "malloc, pthread and SDK lifetimes are native")]

use core::ffi::{CStr, c_char, c_void};
use core::mem::{ManuallyDrop, align_of, size_of};
use core::ops::{Deref, DerefMut};
use core::ptr::{NonNull, null_mut};
use core::slice;

// SAFETY: stdlib.h and mfv3d_shader_abi.c. Objects allocated by libc must
// return to free. The queue and pthread handles are opaque to Rust.
unsafe extern "C" {
    fn calloc(count: usize, size: usize) -> *mut c_void;
    fn free(p: *mut c_void);
    fn getenv(key: *const c_char) -> *const c_char;
    fn strtod(value: *const c_char, end: *mut *const c_char) -> f64;
    fn pectin_shader_commands(count: *mut u32) -> *const u8;
    fn time(result: *mut i64) -> i64;
}

pub(super) fn enabled(key: &CStr) -> bool {
    // SAFETY: Only test presence. No borrow of the environment escapes.
    !unsafe { getenv(key.as_ptr()) }.is_null()
}

pub(super) fn cache_limit() -> u64 {
    let mut end = core::ptr::null();
    // SAFETY: The user's environment is stable while the cache is created.
    // strtod points end into the same NUL-terminated string.
    unsafe {
        let value = getenv(c"MF_SHADER_CACHE_MAX_MB".as_ptr());
        if !value.is_null() && *value != 0 {
            let mb = strtod(value, &mut end);
            if !end.is_null() && *end == 0 && (0.0..1e6).contains(&mb) {
                return (mb * 1048576.0) as u64;
            }
        }
    }
    128 << 20
}

pub(super) fn image_uuid() -> Option<[u8; 16]> {
    let mut count = 0;
    // SAFETY: The SDK adapter returns the load commands of this loaded image,
    // or null. dyld has validated all count commands and keeps them mapped
    // while the plug-in is executing. No image pointer escapes this call.
    unsafe {
        let mut command = pectin_shader_commands(&mut count);
        if command.is_null() {
            return None;
        }
        for _ in 0..count {
            let [kind, size] = command.cast::<[u32; 2]>().read_unaligned();
            if kind == 0x1b {
                // LC_UUID holds the image identifier immediately after the header.
                return (size >= 24).then(|| command.add(8).cast::<[u8; 16]>().read());
            }
            if size < 8 {
                return None;
            }
            command = command.add(size as usize);
        }
    }
    None
}

// A fallible allocation for list nodes and queued writes. Keep ownership
// explicit even when handed to dispatch_async_f.
pub(super) struct Heap<T>(NonNull<T>);

impl<T> Heap<T> {
    pub fn new(value: T) -> Result<Self, T> {
        if align_of::<T>() > 8 {
            return Err(value);
        }
        // SAFETY: malloc on supported LP64 targets gives at least 8-byte alignment.
        let raw = unsafe { calloc(1, size_of::<T>().max(1)) };
        let Some(pointer) = NonNull::new(raw.cast::<T>()) else {
            return Err(value);
        };
        // SAFETY: Fresh suitably sized and aligned space, initialized once.
        unsafe { pointer.as_ptr().write(value) };
        Ok(Self(pointer))
    }

    pub fn into_raw(self) -> *mut T {
        ManuallyDrop::new(self).0.as_ptr()
    }

    /// # Safety
    /// Reclaim exactly once, after all users of the original allocation finish.
    pub unsafe fn from_raw(ptr: *mut T) -> Self {
        // SAFETY: The original Heap pointer is non-null and still owned.
        Self(unsafe { NonNull::new_unchecked(ptr) })
    }
}

impl<T> Deref for Heap<T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: Heap owns the initialized value for the borrow.
        unsafe { self.0.as_ref() }
    }
}

impl<T> DerefMut for Heap<T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: The exclusive owner is borrowed for this access.
        unsafe { self.0.as_mut() }
    }
}

impl<T> Drop for Heap<T> {
    fn drop(&mut self) {
        // SAFETY: The single owner drops the value before freeing its storage.
        unsafe {
            self.0.as_ptr().drop_in_place();
            free(self.0.as_ptr().cast());
        }
    }
}

pub(super) struct Bytes {
    ptr: NonNull<u8>,
    len: usize,
}

impl Bytes {
    pub fn new(len: usize) -> Option<Self> {
        if len > isize::MAX as usize {
            return None;
        }
        // SAFETY: calloc initializes every byte, including on a zero-length request.
        unsafe { Self::take(calloc(1, len.max(1)).cast(), len) }
    }

    pub fn copy(data: &[u8]) -> Option<Self> {
        let mut bytes = Self::new(data.len())?;
        bytes.copy_from_slice(data);
        Some(bytes)
    }

    /// # Safety
    /// The pointer must be null or transfer unique ownership of len initialized
    /// bytes in a malloc block of at most isize::MAX bytes.
    pub unsafe fn take(ptr: *mut u8, len: usize) -> Option<Self> {
        Some(Self {
            ptr: NonNull::new(ptr)?,
            len,
        })
    }
}

impl Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: The allocation stays initialized and owned throughout this borrow.
        unsafe { slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }
}

impl DerefMut for Bytes {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: This borrow uniquely owns the entire initialized allocation.
        unsafe { slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl Drop for Bytes {
    fn drop(&mut self) {
        // SAFETY: take and new both own malloc-compatible allocations.
        unsafe { free(self.ptr.as_ptr().cast()) }
    }
}

pub(super) fn now() -> i64 {
    // SAFETY: time(NULL) returns seconds directly on LP64 Darwin and Linux.
    unsafe { time(null_mut()) }
}

use super::cache::{Cache, State, Write};
use crate::abi::Device;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicPtr, Ordering};

#[repr(C)]
struct Handles {
    lock: *mut c_void,
    done: *mut c_void,
    writer: *mut c_void,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Handles>() == 24 && align_of::<Handles>() == 8);
    assert!(offset_of!(Handles, lock) == 0 && offset_of!(Handles, done) == 8);
    assert!(offset_of!(Handles, writer) == 16);
};

// SAFETY: mfv3d_shader_abi.c owns the opaque objects. Signatures match
// pthread.h and dispatch/queue.h. The non-Darwin comparison headers can
// implement the two dispatch operations as macros.
unsafe extern "C" {
    fn pectin_shader_sync_create(handles: *mut Handles) -> *mut c_void;
    fn pectin_shader_sync_free(sync: *mut c_void);
    fn pthread_mutex_lock(lock: *mut c_void) -> i32;
    fn pthread_mutex_unlock(lock: *mut c_void) -> i32;
    fn pthread_cond_wait(done: *mut c_void, lock: *mut c_void) -> i32;
    fn pthread_cond_broadcast(done: *mut c_void) -> i32;
    #[cfg_attr(not(target_vendor = "apple"), link_name = "pectin_shader_async")]
    fn dispatch_async_f(
        queue: *mut c_void,
        arg: *mut c_void,
        callback: unsafe extern "C" fn(*mut c_void),
    );

}

pub(super) struct Storage {
    owner: NonNull<c_void>,
    handles: Handles,
    state: UnsafeCell<State>,
}

impl Storage {
    pub fn new() -> Option<Self> {
        let mut handles = core::mem::MaybeUninit::uninit();
        // SAFETY: Each call receives exclusive output storage. Failure
        // cleans up the native allocation and leaves the output unread.
        let owner = NonNull::new(unsafe { pectin_shader_sync_create(handles.as_mut_ptr()) })?;
        Some(Self {
            owner,
            // SAFETY: Success initializes all three pointers. A null
            // writer still permits the in-memory cache and its waiters.
            handles: unsafe { handles.assume_init() },
            state: UnsafeCell::new(State::default()),
        })
    }

    // None requests another go after a pending compilation has finished.
    pub fn until<T>(&self, mut action: impl FnMut(&mut State) -> Option<T>) -> T {
        let handles = &self.handles;
        // SAFETY: All State access is serialized by this mutex. The borrow
        // cannot escape the callback and ends before each wait or unlock.
        unsafe {
            pthread_mutex_lock(handles.lock);
            loop {
                if let Some(result) = action(&mut *self.state.get()) {
                    pthread_mutex_unlock(handles.lock);
                    return result;
                }
                pthread_cond_wait(handles.done, handles.lock);
            }
        }
    }

    pub fn notify(&self) {
        // SAFETY: The handle outlives all waiting compilers.
        unsafe { pthread_cond_broadcast(self.handles.done) };
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        // SAFETY: The owning cache either never became public or is drained.
        unsafe { pectin_shader_sync_free(self.owner.as_ptr()) }
    }
}

struct Task {
    cache: *const Cache,
    request: Write,
}

/// # Safety
/// The private queue supplies the unique Task allocated in enqueue. Its
/// cache stays alive through the synchronous drain in free_cache.
unsafe extern "C" fn perform(ptr: *mut c_void) {
    // SAFETY: The serial queue exclusively receives this task. Cache fields
    // are immutable or protected by Storage's mutex, including trim accounting.
    unsafe {
        let task = Heap::<Task>::from_raw(ptr.cast());
        task.request.perform(&*task.cache, None);
    }
}

pub(super) struct Published<'a>(&'a Cache);
impl Deref for Published<'_> {
    type Target = Cache;
    fn deref(&self) -> &Cache {
        self.0
    }
}

impl Cache {
    /// # Safety
    /// dev is live and remains initialized throughout 'a. All access to
    /// shader_cache is atomic until the final, exclusive device teardown.
    pub(super) unsafe fn get<'a>(dev: *mut Device) -> Option<Published<'a>> {
        // SAFETY: This naturally aligned field has pointer-sized atomic storage.
        let slot = unsafe { AtomicPtr::from_ptr(&raw mut (*dev).shader_cache) };
        let mut raw = slot.load(Ordering::Acquire);
        if raw.is_null() {
            let new = Heap::new(Self::new()?).ok()?.into_raw().cast();
            raw = match slot.compare_exchange(null_mut(), new, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => new,
                Err(existing) => {
                    // SAFETY: The losing allocation was never published or enqueued.
                    drop(unsafe { Heap::<Self>::from_raw(new.cast()) });
                    existing
                }
            };
        }
        // SAFETY: Release publication of the initialized cache precedes access.
        // Only free_cache reclaims it after all compilers finish.
        Some(Published(unsafe { &*raw.cast::<Self>() }))
    }
}

impl Published<'_> {
    pub(super) fn enqueue(&self, request: Write) -> bool {
        let Ok(task) = Heap::new(Task {
            cache: self.0,
            request,
        }) else {
            return false;
        };
        let writer = self.storage.handles.writer;
        if writer.is_null() {
            return false;
        }
        // SAFETY: The serial queue receives the unique task. The cache
        // remains live until free_cache drains all accepted callbacks.
        unsafe { dispatch_async_f(writer, task.into_raw().cast(), perform) };
        true
    }
}

/// # Safety
/// The device is exclusively being torn down after the final compiler
/// returns. The calling thread must not be its own dispatch queue.
#[cfg(any(
    all(feature = "compiler-test", feature = "hosted"),
    feature = "diagnostic",
    native_byte_dot,
    native_command_list,
    native_prepared_test
))]
pub(crate) unsafe fn free_cache(dev: *mut Device) {
    // SAFETY: The serial queue outlives the synchronous drain.
    unsafe extern "C" {
        #[cfg_attr(not(target_vendor = "apple"), link_name = "pectin_shader_drain")]
        fn dispatch_sync_f(
            queue: *mut c_void,
            arg: *mut c_void,
            callback: unsafe extern "C" fn(*mut c_void),
        );
    }
    extern "C" fn drained(_: *mut c_void) {}

    // SAFETY: Compilers are quiescent. The queue only borrows the cache
    // allocation and cannot enqueue more writes. Drain before taking ownership.
    unsafe {
        let raw = (*dev).shader_cache.cast::<Cache>();
        if !raw.is_null() {
            let writer = (*raw).storage.handles.writer;
            if !writer.is_null() {
                dispatch_sync_f(writer, null_mut(), drained);
            }
            drop(Heap::from_raw(raw));
            (*dev).shader_cache = null_mut();
        }
    }
}

// A growable array of Copy records used for shader-cache directory entries
// and NIR input ordering. Allocation failure stops collection at its source.
pub(super) struct Array<T: Copy> {
    ptr: NonNull<T>,
    len: usize,
    cap: usize,
}

impl<T: Copy> Array<T> {
    pub fn new() -> Self {
        Self {
            ptr: NonNull::dangling(),
            len: 0,
            cap: 0,
        }
    }

    pub fn push(&mut self, item: T) -> bool {
        if self.len == self.cap {
            let Some(cap) = self.cap.max(128).checked_mul(2) else {
                return false;
            };
            if align_of::<T>() > 8 || size_of::<T>().max(1) > isize::MAX as usize / cap {
                return false;
            }
            // SAFETY: The element alignment and total size fit LP64 libc.
            let raw = unsafe { calloc(cap, size_of::<T>().max(1)) };
            let Some(next) = NonNull::new(raw.cast::<T>()) else {
                return false;
            };
            if self.cap != 0 {
                // SAFETY: The larger new allocation is disjoint and receives
                // exactly the initialized prefix. T is Copy and has no destructor.
                unsafe {
                    next.as_ptr()
                        .copy_from_nonoverlapping(self.ptr.as_ptr(), self.len);
                    free(self.ptr.as_ptr().cast());
                }
            }
            self.ptr = next;
            self.cap = cap;
        }
        // SAFETY: There is now spare capacity at this index.
        unsafe { self.ptr.as_ptr().add(self.len).write(item) };
        self.len += 1;
        true
    }

    pub fn items(&mut self) -> &mut [T] {
        // SAFETY: Only the initialized prefix is exposed and it remains
        // exclusive until this borrow ends. An empty pointer is aligned.
        unsafe { slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl<T: Copy> Drop for Array<T> {
    fn drop(&mut self) {
        if self.cap != 0 {
            // SAFETY: We own the allocation and its elements require no drop.
            unsafe { free(self.ptr.as_ptr().cast()) }
        }
    }
}
