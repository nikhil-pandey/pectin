//! IOMemoryDescriptor::getPhysicalSegment from drivers/storage/request.hpp
//! at 0022adac. Adapted from Cam396/ProjectMalum, commit 0b2264c (MIT),
//! copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![allow(unsafe_code, reason = "Borrowed IOKit descriptor method table")]

use core::ffi::c_void;

// Both native clients check this against the release-specific bindings.
const GET_PHYSICAL_SEGMENT: usize = 43;
const MAPPER_NONE: u32 = 0x800;

type GetSegment = unsafe extern "C" fn(*mut c_void, u64, *mut u64, u32) -> u64;

/// Ask the descriptor itself for a physical address and contiguous byte count.
/// A subdescriptor may clip its parent's range and requires kIOMemoryMapperNone.
///
/// # Safety
/// Retain the live, prepared IOMemoryDescriptor and its mapping throughout
/// this call. The object's vtable must implement the 26B131 method signature.
pub unsafe fn physical_segment(descriptor: *mut c_void, offset: u64) -> (u64, u64) {
    let mut length = 0;
    // SAFETY: The descriptor's own entry has the GetSegment signature. The
    // kernel writes only the borrowed length and does not retain its address.
    let address = unsafe {
        query(descriptor, |get: GetSegment, options| {
            get(descriptor, offset, &mut length, options)
        })
    };
    (address, length)
}

// SAFETY contract: the first word points to a live table containing a
// properly typed method at GET_PHYSICAL_SEGMENT. Read just that slot, since
// neighboring methods have different signatures. The fixture supplies a
// Rust method and the driver supplies an IOKit method.
unsafe fn query<Method: Copy>(
    descriptor: *mut c_void,
    invoke: impl FnOnce(Method, u32) -> u64,
) -> u64 {
    // SAFETY: The descriptor and the selected method satisfy the contract above.
    let get = unsafe {
        let methods = descriptor.cast::<*const Method>().read();
        methods.add(GET_PHYSICAL_SEGMENT).read()
    };
    invoke(get, MAPPER_NONE)
}

#[cfg(test)]
mod tests;
