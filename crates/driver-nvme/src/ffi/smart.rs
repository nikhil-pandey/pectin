//! IOExternalMethodArguments for the NVMeSMARTLib user client.
use crate::identify::Report;
use crate::smart::{self, Read, Request};
use core::ffi::c_void;
use core::mem::offset_of;

#[cfg(test)]
mod tests;

// The macOS 27 layout in kernel/runtime/darwin_abi.hpp. Unused fields are
// opaque. Read only the fields required for the current request.
#[repr(C)]
#[cfg_attr(test, derive(Default))]
struct Arguments {
    version: u32,
    selector: u32,
    async_wake_port: u32,
    async_reference: *mut u64,
    async_reference_count: u32,
    scalar_input: *const u64,
    scalar_input_count: u32,
    structure_input: *const u8,
    structure_input_size: u32,
    structure_input_descriptor: *mut c_void,
    scalar_output: *mut u64,
    scalar_output_count: u32,
    structure_output: *mut c_void,
    structure_output_size: u32,
    structure_output_descriptor: *mut c_void,
    structure_output_maximum_size: u32,
}

const _: () = {
    assert!(size_of::<Arguments>() == 120 && align_of::<Arguments>() == 8);
    assert!(offset_of!(Arguments, async_wake_port) == 8);
    assert!(offset_of!(Arguments, scalar_input) == 32);
    assert!(offset_of!(Arguments, scalar_input_count) == 40);
    assert!(offset_of!(Arguments, structure_input) == 48);
    assert!(offset_of!(Arguments, structure_input_size) == 56);
    assert!(offset_of!(Arguments, structure_input_descriptor) == 64);
    assert!(offset_of!(Arguments, scalar_output) == 72);
    assert!(offset_of!(Arguments, scalar_output_count) == 80);
    assert!(offset_of!(Arguments, structure_output_size) == 96);
    assert!(offset_of!(Arguments, structure_output_descriptor) == 104);
    assert!(size_of::<Request>() == 16 && align_of::<Request>() == 8);
    assert!(offset_of!(Request, destination) == 0 && offset_of!(Request, size) == 8);
    assert!(offset_of!(Request, read) == 12);
    assert!(Read::Health as u32 == 0 && Read::Warning as u32 == 1);
    assert!(Read::Controller as u32 == 2 && Read::FirstNamespace as u32 == 3);
};

/// # Safety
/// Non-null arguments must point to the live kernel record with the accessed
/// fields initialized. Non-null inputs must cover their declared counts and
/// remain readable, with the scalar aligned for u64. Lend a separate writable
/// request until return. The user-space copyout address is never dereferenced.
unsafe fn decode(selector: u32, args: *const Arguments, out: *mut Request) -> i32 {
    const BAD_ARGUMENT: i32 = 0xe000_02c2u32 as i32;
    const UNSUPPORTED: i32 = 0xe000_02c7u32 as i32;

    if args.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: The live record supplies these fields before any input is read.
    if unsafe {
        (*args).async_wake_port != 0
            || !(*args).structure_input_descriptor.is_null()
            || !(*args).structure_output_descriptor.is_null()
            || (*args).structure_output_size != 0
    } {
        return BAD_ARGUMENT;
    }
    // SAFETY: These are the synchronous request fields in the live record.
    let (scalar, scalar_count, input, input_size, output_count, has_output) = unsafe {
        (
            (*args).scalar_input,
            (*args).scalar_input_count,
            (*args).structure_input,
            (*args).structure_input_size,
            (*args).scalar_output_count,
            !(*args).scalar_output.is_null(),
        )
    };
    let scalar = (!scalar.is_null()).then_some(|| {
        // SAFETY: decode requests this value only for one declared scalar.
        unsafe { scalar.read() }
    });
    let input = (!input.is_null()).then_some(Report(|offset| {
        // SAFETY: decode checks for exactly 12 or 16 bytes before reading each
        // packed field and reads NUMD only for the 16-byte request.
        unsafe { input.add(offset).read_volatile() }
    }));
    let request = smart::decode(
        selector,
        scalar_count,
        scalar,
        input_size,
        input,
        output_count,
        has_output,
    );
    let status = match request.read {
        Read::BadArgument => return BAD_ARGUMENT,
        Read::Unsupported => return UNSUPPORTED,
        Read::Warning => 0,
        _ if request.destination == 0 => BAD_ARGUMENT,
        _ => 0,
    };
    // SAFETY: The caller owns the output. Preserve the original assignment
    // for a decoded command even when its copyout address was zero.
    unsafe { out.write(request) };
    status
}

/// # Safety
/// The native user client must satisfy the record and buffer requirements of
/// decode and keep the output disjoint from the record and its inputs.
// SAFETY: smart_read lends the IOKit arguments and a private stack request.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_decode(
    selector: u32,
    args: *const Arguments,
    out: *mut Request,
) -> i32 {
    // SAFETY: The kernel retains the arguments for this synchronous call.
    unsafe { decode(selector, args, out) }
}
