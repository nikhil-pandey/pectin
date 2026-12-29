//! Private, synchronously submitted buffers for the standalone GPU diagnostic.
//! The native launcher owns the device and performs the signal-aware map probe.
#![allow(
    unsafe_code,
    reason = "The launcher lends a live mf_device and its backend owns the mapped allocations"
)]

use crate::abi::{self, SubmitTfu};
use crate::device_ffi::{allocate_buffer, release_buffer};
use crate::job;
use core::ffi::{CStr, c_void};
use core::ptr::NonNull;

pub use crate::job::Surface as Image;
pub use crate::job::format::{BGRA8_UNORM, D24S8, D32F};
pub use crate::job::{RASTER, UIF_XOR};

mod pipeline;
mod render;

pub use pipeline::{Compute, Pipeline};
pub use render::{Depth, Draw, Index, Job, Stencil};

pub struct Context {
    device: NonNull<abi::Device>,
    log: *mut c_void,
}

// SAFETY: libc provides fallible storage with the alignment required for
// the native LP64 descriptors. Release each allocation exactly once.
unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn calloc(count: usize, size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
}

pub struct Buffer<'a> {
    context: &'a Context,
    bo: NonNull<abi::Buffer>,
    map: *mut u32,
    words: usize,
}

pub struct Surface<'a> {
    buffer: Buffer<'a>,
    image: Image,
}

/// Preparing a transfer borrows both surfaces until synchronous submission.
pub struct Transfer<'a> {
    context: &'a Context,
    submit: SubmitTfu,
}

impl Context {
    /// # Safety
    /// Supply the single diagnostic device returned by pectin_gpu_open and
    /// keep it live until this context and its buffers are finished. The
    /// backend must initialize private mappings and complete CPU/GPU cache
    /// synchronization and all GPU accesses before returning from submit.
    /// Lend the native stdout FILE for the lifetime of the context.
    pub unsafe fn from_raw(device: *mut c_void, log: *mut c_void) -> Option<Self> {
        Some(Self {
            device: NonNull::new(device.cast())?,
            log,
        })
    }

    pub fn as_ptr(&self) -> *mut c_void {
        self.device.as_ptr().cast()
    }

    pub fn buffer(&self, name: &CStr, words: usize) -> Option<Buffer<'_>> {
        let bytes = u32::try_from(words).ok()?.checked_mul(4)?;
        if bytes == 0 {
            return None;
        }
        // SAFETY: The backend borrows the name and device during allocation.
        // Its result is owned exclusively by this buffer until Drop.
        let raw = unsafe { allocate_buffer(self.device.as_ptr(), bytes, name.as_ptr(), true) };
        let bo = NonNull::new(raw)?;
        // SAFETY: The allocator returned a newly initialized record.
        let info = unsafe { bo.as_ref() };
        let map = info.map.cast::<u32>();
        let buffer = Buffer {
            context: self,
            bo,
            map,
            words,
        };
        (bytes <= info.size && !map.is_null() && map.is_aligned()).then_some(buffer)
    }

    pub fn raster(&self, name: &CStr, width: u32, height: u32) -> Option<Surface<'_>> {
        let buffer = self.buffer(name, width.checked_mul(height)? as usize)?;
        let image =
            job::raster_surface(buffer.bo.as_ptr(), 0, width, height, width * 4, BGRA8_UNORM);
        Some(Surface { buffer, image })
    }

    pub fn tiled(&self, name: &CStr, width: u32, height: u32, format: u32) -> Option<Surface<'_>> {
        let bytes = job::uif_size(width, height, format);
        let buffer = self.buffer(name, bytes.div_ceil(4) as usize)?;
        let image = job::uif_surface(buffer.bo.as_ptr(), 0, width, height, format);
        Some(Surface { buffer, image })
    }
}

impl Buffer<'_> {
    pub(crate) fn raw(&self) -> *mut abi::Buffer {
        self.bo.as_ptr()
    }

    pub fn word_count(&self) -> usize {
        self.words
    }

    pub fn words_mut(&mut self) -> &mut [u32] {
        // SAFETY: The allocator supplies initialized, aligned storage of
        // checked capacity. The unique borrow excludes descriptors retaining
        // this buffer. No GPU work remains in flight between calls.
        unsafe { core::slice::from_raw_parts_mut(self.map, self.words) }
    }

    pub fn word(&self, index: usize) -> u32 {
        assert!(index < self.words);
        // SAFETY: This is a bounded scalar copy from the same checked map.
        // No reference into GPU-writable storage escapes across a submission.
        unsafe { self.map.add(index).read() }
    }

    pub fn floats(&mut self, values: &[f32]) {
        for (dst, src) in self.words_mut()[..values.len()].iter_mut().zip(values) {
            *dst = src.to_bits();
        }
    }
}

impl Drop for Buffer<'_> {
    fn drop(&mut self) {
        // SAFETY: Release the unique BO after all synchronous users finish,
        // including when the initial mapping failed validation.
        unsafe { release_buffer(self.context.device.as_ptr(), self.bo.as_ptr()) }
    }
}

impl Surface<'_> {
    pub fn image(&self) -> &Image {
        &self.image
    }

    pub fn words_mut(&mut self) -> &mut [u32] {
        self.buffer.words_mut()
    }

    pub fn word(&self, index: usize) -> u32 {
        self.buffer.word(index)
    }

    pub fn transfer<'a>(&'a self, output: &'a mut Surface<'_>) -> Option<Transfer<'a>> {
        // SAFETY: Each immutable descriptor retains its own initialized BO.
        // No mapping is read or written while preparing the transfer.
        let (src, dst) = unsafe { (self.buffer.bo.as_ref(), output.buffer.bo.as_ref()) };
        let transfer = job::transfer(&self.image, &output.image, src, dst)?;
        transfer.record_sync();
        Some(Transfer {
            context: self.buffer.context,
            submit: transfer.submit,
        })
    }
}

impl Transfer<'_> {
    pub fn registers(&self) -> [u32; 4] {
        let s = &self.submit;
        [s.icfg, s.iis, s.ios, s.v71_ioc]
    }

    /// # Safety
    /// Both surfaces must belong to this device and cover the full transfer.
    /// No other CPU or GPU access may overlap the destination.
    pub unsafe fn submit(self) -> bool {
        let dev = self.context.device.as_ptr();
        // SAFETY: The live diagnostic device has the offline or IOKit table.
        // The transfer borrows both BOs until synchronous submission returns.
        unsafe {
            let ops = &*(*dev).ops;
            let backend = (*dev).backend;
            match ops.builtin() {
                Some(builtin) => (builtin.submit_tfu)(backend, &self.submit),
                None => ops.submit_tfu.expect("diagnostic backend has TFU")(backend, &self.submit),
            }
        }
    }
}
