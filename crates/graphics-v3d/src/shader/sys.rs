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
    fn pectin_shader_uuid(id: *mut u8) -> bool;
    fn pectin_shader_user_cache(path: *mut u8, capacity: usize) -> usize;
    fn pectin_shader_directory(dir: *const c_char, create: bool) -> bool;
    fn pectin_shader_open(path: *const c_char, size: *mut u64) -> i32;
    fn pread(fd: i32, dst: *mut u8, size: usize, offset: i64) -> isize;
    fn futimes(fd: i32, times: *const c_void) -> i32;
    fn close(fd: i32) -> i32;
    fn pectin_shader_write(
        path: *const c_char,
        serial: u32,
        header: *const u8,
        size: usize,
        data: *const u8,
        len: usize,
    ) -> bool;
    fn pectin_shader_opendir(path: *const c_char) -> *mut c_void;
    fn pectin_shader_closedir(dir: *mut c_void);
    fn pectin_shader_next(dir: *mut c_void, metadata: *mut Metadata) -> *const c_char;
    fn pectin_shader_unlink(dir: *mut c_void, name: *const c_char) -> bool;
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
    let mut id = [0; 16];
    // SAFETY: A Mach-O LC_UUID command contains exactly 16 bytes.
    unsafe { pectin_shader_uuid(id.as_mut_ptr()) }.then_some(id)
}

pub(super) fn user_cache(path: &mut [u8]) -> usize {
    // SAFETY: confstr is bounded by the supplied capacity, including the NUL.
    unsafe { pectin_shader_user_cache(path.as_mut_ptr(), path.len()) }
}

pub(super) fn private_directory(dir: &CStr, create: bool) -> bool {
    // SAFETY: The bridge uses the live, terminated path only during this call.
    unsafe { pectin_shader_directory(dir.as_ptr(), create) }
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

    pub fn into_raw(self) -> *mut u8 {
        ManuallyDrop::new(self).ptr.as_ptr()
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

pub(super) struct File {
    fd: i32,
    pub size: u64,
}

impl File {
    pub fn open(path: &CStr) -> Option<Self> {
        let mut size = 0;
        // SAFETY: The bridge checks ownership and type on the opened descriptor.
        let fd = unsafe { pectin_shader_open(path.as_ptr(), &mut size) };
        if fd < 0 {
            None
        } else {
            Some(Self { fd, size })
        }
    }

    pub fn read(&self, dst: &mut [u8], offset: usize) -> bool {
        // SAFETY: pread can only write the provided range of the live slice.
        unsafe { pread(self.fd, dst.as_mut_ptr(), dst.len(), offset as i64) == dst.len() as isize }
    }

    pub fn touch(&self) {
        // SAFETY: A null times array uses the current time for both timestamps.
        unsafe { futimes(self.fd, core::ptr::null()) };
    }

    pub fn write(path: &CStr, header: &[u8], data: &[u8]) -> bool {
        use core::sync::atomic::{AtomicU32, Ordering};
        static SERIAL: AtomicU32 = AtomicU32::new(0);
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        // SAFETY: All buffers are live for the synchronous temporary-file write.
        unsafe {
            pectin_shader_write(
                path.as_ptr(),
                serial,
                header.as_ptr(),
                header.len(),
                data.as_ptr(),
                data.len(),
            )
        }
    }
}

impl Drop for File {
    fn drop(&mut self) {
        // SAFETY: The descriptor belongs to this File alone.
        unsafe { close(self.fd) };
    }
}

pub(super) struct Directory(NonNull<c_void>);

#[derive(Default, Copy, Clone)]
#[repr(C)]
pub(super) struct Metadata {
    pub size: u64,
    pub seconds: i64,
    pub nanos: i64,
}

impl Directory {
    pub fn open(path: &CStr) -> Option<Self> {
        // SAFETY: The NUL-terminated path remains live until opendir returns.
        NonNull::new(unsafe { pectin_shader_opendir(path.as_ptr()) }).map(Self)
    }

    pub fn next(&mut self) -> Option<(&CStr, Metadata)> {
        let mut metadata = Metadata::default();
        // SAFETY: readdir owns this string until the next mutable call or close.
        let name = unsafe { pectin_shader_next(self.0.as_ptr(), &mut metadata) };
        if name.is_null() {
            return None;
        }
        // SAFETY: The borrow prevents advancing or closing this directory.
        Some((unsafe { CStr::from_ptr(name) }, metadata))
    }

    pub fn unlink(&self, name: &CStr) -> bool {
        // SAFETY: Both the DIR handle and name remain valid for unlinkat.
        unsafe { pectin_shader_unlink(self.0.as_ptr(), name.as_ptr()) }
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        // SAFETY: The DIR has one owner and no outstanding readdir results.
        unsafe { pectin_shader_closedir(self.0.as_ptr()) };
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

// SAFETY: mfv3d_shader_abi.c owns the SDK's opaque pthread and dispatch objects.
// Publication happens after creation. Drain before freeing any borrowed data.
unsafe extern "C" {
    fn pectin_shader_sync_create() -> *mut c_void;
    fn pectin_shader_sync_free(sync: *mut c_void);
    fn pectin_shader_lock(sync: *mut c_void);
    fn pectin_shader_unlock(sync: *mut c_void);
    fn pectin_shader_wait(sync: *mut c_void);
    fn pectin_shader_notify(sync: *mut c_void);
    fn pectin_shader_async(
        sync: *mut c_void,
        arg: *mut c_void,
        callback: unsafe extern "C" fn(*mut c_void),
    ) -> bool;
    fn pectin_shader_drain(sync: *mut c_void);
}

pub(super) struct Storage {
    sync: NonNull<c_void>,
    state: UnsafeCell<State>,
}

impl Storage {
    pub fn new() -> Option<Self> {
        // SAFETY: Successful creation returns a fresh, fully initialized handle.
        let sync = NonNull::new(unsafe { pectin_shader_sync_create() })?;
        Some(Self {
            sync,
            state: UnsafeCell::new(State::default()),
        })
    }

    // None requests another go after a pending compilation has finished.
    pub fn until<T>(&self, mut action: impl FnMut(&mut State) -> Option<T>) -> T {
        let sync = self.sync.as_ptr();
        // SAFETY: All State access is serialized by this mutex. The borrow
        // cannot escape the callback and ends before each wait or unlock.
        unsafe {
            pectin_shader_lock(sync);
            loop {
                if let Some(result) = action(&mut *self.state.get()) {
                    pectin_shader_unlock(sync);
                    return result;
                }
                pectin_shader_wait(sync);
            }
        }
    }

    pub fn notify(&self) {
        // SAFETY: The handle outlives all waiting compilers.
        unsafe { pectin_shader_notify(self.sync.as_ptr()) }
    }
}

impl Drop for Storage {
    fn drop(&mut self) {
        // SAFETY: The owning cache either never became public or is drained.
        unsafe { pectin_shader_sync_free(self.sync.as_ptr()) }
    }
}

struct Task {
    cache: *const Cache,
    request: Write,
}

/// # Safety
/// The private queue supplies the unique Task allocated in enqueue. Its
/// cache stays alive through the synchronous drain in mf_shader_cache_free.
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
        // Only mf_shader_cache_free reclaims it after all compilers finish.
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
        let ptr = task.into_raw();
        // SAFETY: Ownership moves to the queue iff it accepts the callback.
        // The cache outlives each queued access by the caller's contract.
        if unsafe { pectin_shader_async(self.storage.sync.as_ptr(), ptr.cast(), perform) } {
            true
        } else {
            // SAFETY: The bridge did not schedule a callback. Reclaim once.
            drop(unsafe { Heap::from_raw(ptr) });
            false
        }
    }
}

/// # Safety
/// The device is exclusively being torn down after the final compiler
/// returns. The calling thread must not be its own dispatch queue.
// SAFETY: Sole mfv3d.h definition. mf_device_finish observes these obligations.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_shader_cache_free(dev: *mut Device) {
    // SAFETY: Compilers are quiescent. The queue only borrows the cache
    // allocation and cannot enqueue more writes. Drain before taking ownership.
    unsafe {
        let raw = (*dev).shader_cache.cast::<Cache>();
        if !raw.is_null() {
            pectin_shader_drain((*raw).storage.sync.as_ptr());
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
