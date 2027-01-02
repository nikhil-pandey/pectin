//! Read-only QuartzCore and SkyLight mappings retained for the life of the plug-in.
#![allow(
    unsafe_code,
    reason = "native/metallib.h supplies process-lifetime mappings and borrowed Metal names"
)]

mod opengl;

use crate::metallib::{self, Compute, Render, Source};
use core::ffi::{CStr, c_char};
use core::mem::offset_of;
use core::ptr;
use core::slice;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering};

#[repr(C)]
struct Mapping {
    bytes: *const u8,
    length: usize,
}

#[repr(C)]
struct Code {
    bytes: *const u8,
    length: usize,
    origin: *const c_char,
}

const _: () = {
    assert!(size_of::<Source>() == 8 && align_of::<Source>() == 4);
    assert!(offset_of!(Source, library) == 0 && offset_of!(Source, foreign) == 4);
    assert!(size_of::<Compute>() == 3 && align_of::<Compute>() == 1);
    assert!(offset_of!(Compute, builtin) == 0 && offset_of!(Compute, saxpy) == 1);
    assert!(offset_of!(Compute, listed) == 2);
    assert!(size_of::<Render>() == 4 && align_of::<Render>() == 1);
    assert!(offset_of!(Render, glass) == 0 && offset_of!(Render, needs_shader) == 1);
    assert!(offset_of!(Render, generic) == 2 && offset_of!(Render, compile_now) == 3);
    assert!(size_of::<Mapping>() == 16 && align_of::<Mapping>() == 8);
    assert!(offset_of!(Mapping, bytes) == 0 && offset_of!(Mapping, length) == 8);
    assert!(size_of::<Code>() == 24 && align_of::<Code>() == 8);
    assert!(offset_of!(Code, bytes) == 0 && offset_of!(Code, length) == 8);
    assert!(offset_of!(Code, origin) == 16);
};

/// # Safety
/// Keep any non-null UTF8String live until return.
// SAFETY: Unique path classification entry in native/metallib.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_library_source(path: *const c_char) -> Source {
    // SAFETY: The caller holds the path or URL throughout classification.
    let path = (!path.is_null()).then(|| unsafe { CStr::from_ptr(path) }.to_bytes());
    metallib::source(path.unwrap_or_default())
}

/// # Safety
/// Keep any non-null UTF8String live until return.
// SAFETY: Unique native/metallib.h entry for pipeline name classification.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_compute_name(name: *const c_char) -> Compute {
    // SAFETY: The caller holds the compute function or pipeline until return.
    let name = (!name.is_null()).then(|| unsafe { CStr::from_ptr(name) }.to_bytes());
    metallib::compute(name.unwrap_or_default())
}

/// # Safety
/// Borrow a live NUL-terminated fragment name for this call.
// SAFETY: Unique WindowServer pipeline classification entry in native/metallib.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_render_name(
    name: *const c_char,
    fragment: i32,
    level: i32,
) -> Render {
    // SAFETY: The creator checked the name before allocating the pipeline.
    metallib::render(unsafe { CStr::from_ptr(name) }.to_bytes(), fragment, level)
}

type Open = unsafe extern "C" fn(i32) -> Mapping;

struct Library {
    tried: AtomicBool,
    bytes: AtomicPtr<u8>,
    length: AtomicUsize,
}

impl Library {
    const fn empty() -> Self {
        Self {
            tried: AtomicBool::new(false),
            bytes: AtomicPtr::new(ptr::null_mut()),
            length: AtomicUsize::new(0),
        }
    }

    /// # Safety
    /// A successful open must return a permanent, immutable, readable mapping.
    unsafe fn load(&self, source: i32, open: Open) -> Option<&'static [u8]> {
        // Claim the one attempt before opening. A racing lookup sees a
        // miss while the archive is unavailable, without waiting or retrying.
        if !self.tried.load(Ordering::Relaxed) && !self.tried.swap(true, Ordering::Relaxed) {
            // SAFETY: The native callback maps the requested system file
            // read-only and never unmaps it, even for an unrecognized format.
            let mapping = unsafe { open(source) };
            if mapping.bytes.is_null() || mapping.length > isize::MAX as usize {
                return None;
            }
            // SAFETY: This single mapping contains every byte of the file.
            let data = unsafe { slice::from_raw_parts(mapping.bytes, mapping.length) };
            let archive = metallib::archive(data)?;
            self.length.store(archive.len(), Ordering::Relaxed);
            self.bytes
                .store(archive.as_ptr().cast_mut(), Ordering::Release);
            return Some(archive);
        }
        let bytes = self.bytes.load(Ordering::Acquire);
        if bytes.is_null() {
            return None;
        }
        // SAFETY: Acquiring the non-null pointer also observes its published
        // length. Neither field changes after publication. No writes are made
        // through this pointer to the read-only archive.
        Some(unsafe { slice::from_raw_parts(bytes, self.length.load(Ordering::Relaxed)) })
    }
}

/// # Safety
/// Supply a live optional C name and a synchronous non-unwinding callback
/// meeting Library::load's mapping contract. Returned slices stay mapped.
// SAFETY: Unique native/metallib.h entry for all built-in AIR lookups.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_library_air(
    source: i32,
    name: *const c_char,
    open: Open,
) -> Code {
    static QUARTZ_CORE: Library = Library::empty();
    static SKY_LIGHT: Library = Library::empty();
    // SAFETY: The caller holds the name until the lookup completes.
    let name = (!name.is_null()).then(|| unsafe { CStr::from_ptr(name) }.to_bytes());
    let (code, origin) = metallib::lookup(source, name, |source| {
        let library = match source {
            metallib::QUARTZ_CORE => &QUARTZ_CORE,
            metallib::SKY_LIGHT => &SKY_LIGHT,
            _ => return None,
        };
        // SAFETY: Only the two native library IDs reach the mapper.
        unsafe { library.load(source, open) }
    });
    Code {
        bytes: code.map_or(ptr::null(), <[u8]>::as_ptr),
        length: code.map_or(0, <[u8]>::len),
        origin: origin.as_ptr(),
    }
}
