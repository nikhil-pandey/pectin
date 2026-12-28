//! Test-only bridge for tests/metal/test_slice.cpp. Production uses the safe CLI.
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

mod slice;

#[allow(
    unsafe_code,
    reason = "borrow the existing C++ test's writable byte spans"
)]
mod ffi {
    use super::slice::{self, Segment};

    /// # Safety
    /// Supply an exclusively writable, initialized span of `len` bytes for this call.
    // SAFETY: Unique symbol declared in tests/metal/slice_rust.hpp.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_test_metal_page(
        data: *mut u8,
        len: usize,
        offset: usize,
        imports: u32,
    ) -> bool {
        // SAFETY: The nonempty test array is exclusively borrowed until return.
        let page = unsafe { std::slice::from_raw_parts_mut(data, len) };
        slice::adapt_page(page, offset, imports).is_ok()
    }

    /// # Safety
    /// Supply disjoint, initialized, exclusively writable file and starts arrays
    /// of the given lengths for this call.
    // SAFETY: Unique symbol declared in tests/metal/slice_rust.hpp.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_test_metal_segment(
        data: *mut u8,
        len: usize,
        vmaddr: u64,
        fileoff: u64,
        filesize: u64,
        starts: *mut u8,
        size: usize,
        imports: u32,
    ) -> bool {
        // SAFETY: The test passes separate live file and record arrays.
        let file = unsafe { std::slice::from_raw_parts_mut(data, len) };
        // SAFETY: The initialized starts record does not overlap the file.
        let record = unsafe { std::slice::from_raw_parts_mut(starts, size) };
        if fileoff > len as u64 || filesize > len as u64 - fileoff {
            return false;
        }
        // The SDK test keeps its starts record separate from the synthetic file.
        // Join them here to exercise the same in-place path as the CLI.
        let mut image = file.to_vec();
        image.extend_from_slice(record);
        let segment = Segment {
            vmaddr,
            fileoff,
            filesize,
        };
        let result = slice::adapt_segment(&mut image, segment, len..len + size, imports);
        file.copy_from_slice(&image[..len]);
        record.copy_from_slice(&image[len..]);
        result.is_ok()
    }

    /// # Safety
    /// Supply an exclusively writable, initialized span of `len` bytes for this call.
    // SAFETY: Unique symbol declared in tests/metal/slice_rust.hpp.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_test_metal_slice(data: *mut u8, len: usize) -> bool {
        // SAFETY: The nonempty test array is exclusively borrowed until return.
        let file = unsafe { std::slice::from_raw_parts_mut(data, len) };
        slice::prepare_slice(file).is_ok()
    }
}
