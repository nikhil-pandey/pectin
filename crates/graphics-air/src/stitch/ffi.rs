//! Metal owns and frees the reflection reply. Its two entry points live
//! alongside the standalone function-constant inspection API in air_stitch.h.
#![allow(
    unsafe_code,
    reason = "Metal supplies borrowed C arrays and frees the reply with free()"
)]

use super::constants::{self, Constant, LIMIT, WIDTH};
#[cfg(not(feature = "hosted"))]
use super::constants::{Declaration, NAME_MAX};
use super::{Error, Module, OutOfMemory, reflection};
use crate::storage::diagnostic;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::ptr::{self, null_mut};
use core::slice;

// SAFETY: These are the standard C allocator signatures from stdlib.h.
unsafe extern "C" {
    fn realloc(ptr: *mut c_void, size: usize) -> *mut c_void;
    fn free(ptr: *mut c_void);
}

#[derive(Default)]
pub(super) struct Blob {
    data: *mut u8,
    length: usize,
    capacity: usize,
}

impl Blob {
    pub(super) fn len(&self) -> usize {
        self.length
    }

    pub(super) fn append(&mut self, bytes: &[u8]) -> Result<(), OutOfMemory> {
        let end = self.length.checked_add(bytes.len()).ok_or(OutOfMemory)?;
        if end > self.capacity {
            let capacity = end
                .max(1024)
                .checked_next_power_of_two()
                .filter(|&size| size <= isize::MAX as usize)
                .ok_or(OutOfMemory)?;
            // SAFETY: This private buffer is either null or still uniquely
            // owned. On failure realloc leaves the previous allocation live.
            let data = unsafe { realloc(self.data.cast(), capacity).cast::<u8>() };
            if data.is_null() {
                return Err(OutOfMemory);
            }
            self.data = data;
            self.capacity = capacity;
        }
        if !bytes.is_empty() {
            // SAFETY: end fits in the allocation. No reference to its
            // contents escapes this owner, so the input cannot overlap.
            unsafe {
                ptr::copy_nonoverlapping(bytes.as_ptr(), self.data.add(self.length), bytes.len())
            };
        }
        self.length = end;
        Ok(())
    }

    pub(super) fn patch(&mut self, offset: usize, bytes: &[u8]) {
        if self.length != 0 {
            // SAFETY: Exactly the first length bytes are initialized and the
            // mutable owner excludes any overlapping access to this region.
            let data = unsafe { slice::from_raw_parts_mut(self.data, self.length) };
            data[offset..][..bytes.len()].copy_from_slice(bytes);
        }
    }

    fn release(mut self) -> (*mut c_void, usize) {
        (core::mem::take(&mut self.data).cast(), self.length)
    }
}

impl Drop for Blob {
    fn drop(&mut self) {
        // SAFETY: The sole owner holds a C allocation or null after transfer.
        unsafe { free(self.data.cast()) };
    }
}

#[cfg(not(feature = "hosted"))]
#[repr(C)]
#[cfg_attr(test, derive(Clone, Copy, Debug, Eq, PartialEq))]
struct RawDeclaration {
    name: [u8; NAME_MAX],
    index: u32,
    data_type: u32,
    size: u32,
    required: c_int,
}

#[repr(C)]
struct RawConstant {
    name: *const c_char,
    index: c_int,
    data_type: u32,
    size: u32,
    bytes: *const u8,
}

#[cfg(not(feature = "hosted"))]
const _: () = {
    assert!(size_of::<RawDeclaration>() == 80 && align_of::<RawDeclaration>() == 4);
    assert!(offset_of!(RawDeclaration, index) == 64);
    assert!(offset_of!(RawDeclaration, data_type) == 68);
    assert!(offset_of!(RawDeclaration, size) == 72);
    assert!(offset_of!(RawDeclaration, required) == 76);
};

const _: () = {
    assert!(size_of::<RawConstant>() == 32 && align_of::<RawConstant>() == 8);
    assert!(offset_of!(RawConstant, index) == 8);
    assert!(offset_of!(RawConstant, data_type) == 12);
    assert!(offset_of!(RawConstant, size) == 16);
    assert!(offset_of!(RawConstant, bytes) == 24);
};

/// # Safety
/// The caller lends one allocation of size initialized, immutable bytes
/// until the LLVM reader has copied the input.
unsafe fn parse(data: *const c_void, size: usize) -> Option<Module> {
    let bytes = if size == 0 {
        &[]
    } else if data.is_null() || size > isize::MAX as usize {
        return None;
    } else {
        // SAFETY: This checked range is borrowed only during the copy.
        unsafe { slice::from_raw_parts(data.cast(), size) }
    };
    Module::parse(bytes).ok()
}

/// # Safety
/// The bitcode and optional NUL-terminated function name are readable for
/// the call. The aligned out and out_size slots and optional err_size byte
/// buffer are separate, exclusively writable regions. Each region fits in
/// one allocation. The caller frees any returned blob exactly once.
// SAFETY: This is the malloc-returning reflection export of air_stitch.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_stitching_reflection(
    bitcode: *const c_void,
    size: usize,
    function: *const c_char,
    out: *mut *mut c_void,
    out_size: *mut usize,
    err: *mut c_char,
    err_size: usize,
) -> c_int {
    // SAFETY: The caller supplies the buffers and lifetimes described above.
    unsafe { stitch(bitcode, size, function, out, out_size, err, err_size) }
}

/// # Safety
/// The input and output regions must satisfy the `mf_air_stitching_reflection` contract above.
unsafe fn stitch(
    bitcode: *const c_void,
    size: usize,
    function: *const c_char,
    out: *mut *mut c_void,
    out_size: *mut usize,
    err: *mut c_char,
    err_size: usize,
) -> c_int {
    if out.is_null() || out_size.is_null() {
        return -1;
    }
    // SAFETY: Both result slots are exclusively writable, including on error.
    unsafe {
        out.write(null_mut());
        out_size.write(0);
    }
    // SAFETY: The caller lends the diagnostic buffer and disjoint input.
    let mut message = unsafe { diagnostic(err, err_size) };
    // SAFETY: The bitcode is readable throughout the copy.
    let Some(module) = (unsafe { parse(bitcode, size) }) else {
        return message.report(Error::Stitch(b"the function's AIR is not readable bitcode"));
    };
    let name = if function.is_null() {
        None
    } else {
        // SAFETY: The caller lends this NUL-terminated string for the call.
        Some(unsafe { CStr::from_ptr(function) }.to_bytes())
    };
    match reflection(&module, name) {
        Ok(blob) => {
            let (data, length) = blob.release();
            // SAFETY: The result slots receive sole ownership and its byte length.
            unsafe {
                out.write(data);
                out_size.write(length);
            }
            0
        }
        Err(error) => message.report(error),
    }
}

// SAFETY: air_stitch.h uses unsigned for both the type and its byte count.
#[cfg(not(feature = "hosted"))]
#[unsafe(no_mangle)]
extern "C" fn mf_air_fc_dt_size(data_type: u32) -> u32 {
    constants::type_size(data_type)
}

/// # Safety
/// The bitcode spans size readable, initialized bytes. Non-null out and
/// err span max aligned records and err_size bytes respectively, writable
/// exclusively for the call. Regions are disjoint, each in one allocation.
// SAFETY: The native record layout matches mf_air_fc_decl in air_stitch.h.
#[cfg(not(feature = "hosted"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_function_constant_decls(
    bitcode: *const c_void,
    size: usize,
    out: *mut RawDeclaration,
    max: c_int,
    err: *mut c_char,
    err_size: usize,
) -> c_int {
    // SAFETY: The caller supplies the buffers and lifetimes described above.
    unsafe { read_declarations(bitcode, size, out, max, err, err_size) }
}

/// # Safety
/// The input and output regions must satisfy the `mf_air_function_constant_decls` contract above.
#[cfg(not(feature = "hosted"))]
unsafe fn read_declarations(
    bitcode: *const c_void,
    size: usize,
    out: *mut RawDeclaration,
    max: c_int,
    err: *mut c_char,
    err_size: usize,
) -> c_int {
    // SAFETY: The diagnostic buffer is exclusively writable for this call.
    let mut message = unsafe { diagnostic(err, err_size) };
    // SAFETY: The caller lends the bitcode until the copy completes.
    let Some(module) = (unsafe { parse(bitcode, size) }) else {
        return message.report(Error::Constants(b"the AIR is not readable bitcode"));
    };
    let store = |index: usize, d: Declaration<'_>| {
        if !out.is_null() && index < max.max(0) as usize && d.name.len() < NAME_MAX {
            // SAFETY: index selects a live exclusive slot. The validated name
            // fits with its NUL. Leave bytes past it unchanged, as snprintf does.
            unsafe {
                let record = out.add(index);
                let name = (&raw mut (*record).name).cast::<u8>();
                ptr::copy_nonoverlapping(d.name.as_ptr(), name, d.name.len());
                name.add(d.name.len()).write(0);
                (&raw mut (*record).index).write(d.index);
                (&raw mut (*record).data_type).write(d.data_type);
                (&raw mut (*record).size).write(d.size);
                (&raw mut (*record).required).write(c_int::from(d.required));
            }
        }
    };
    match constants::declarations(&module, store) {
        Ok(count) => count as c_int,
        Err(error) => message.report(error),
    }
}

/// # Safety
/// set is a writable aligned pair. For positive count, bitcode and values
/// are immutable initialized arrays of the declared sizes. Each non-null
/// name is a C string. Non-null payloads of at most WIDTH bytes hold
/// their stated bytes. Larger payloads are skipped without reading them.
/// bytes and any err buffer are exclusively writable for their full sizes.
/// Each region spans one live allocation, with outputs disjoint from all
/// other regions. All storage lives through the call.
// SAFETY: The pointer layouts and widths follow mf_air_resolve_constants.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_resolve_constants(
    bitcode: *const c_void,
    size: usize,
    values: *const RawConstant,
    count: c_int,
    set: *mut [u64; 2],
    bytes: *mut [[MaybeUninit<u8>; WIDTH]; LIMIT],
    err: *mut c_char,
    err_size: usize,
) -> c_int {
    // SAFETY: The caller supplies the buffers and lifetimes described above.
    unsafe { resolve((bitcode, size), values, count, set, bytes, err, err_size) }
}

/// # Safety
/// The input and output regions must satisfy the `mf_air_resolve_constants` contract above.
unsafe fn resolve(
    (bitcode, size): (*const c_void, usize),
    values: *const RawConstant,
    count: c_int,
    set: *mut [u64; 2],
    bytes: *mut [[MaybeUninit<u8>; WIDTH]; LIMIT],
    err: *mut c_char,
    err_size: usize,
) -> c_int {
    if set.is_null() {
        return -1;
    }
    // SAFETY: set always points to two exclusive, aligned output words.
    unsafe { set.write([0; 2]) };
    if count <= 0 {
        return 0; // Unspecialized functions do not inspect bitcode or clear err.
    }
    if values.is_null() || bytes.is_null() {
        return -1;
    }
    // SAFETY: The caller lends a separate writable diagnostic buffer.
    let mut message = unsafe { diagnostic(err, err_size) };
    // SAFETY: The caller lends the input bitcode for the LLVM copy.
    let Some(module) = (unsafe { parse(bitcode, size) }) else {
        return message.report(Error::Constants(b"the AIR is not readable bitcode"));
    };
    // SAFETY: Positive c_int counts of these 32-byte records fit in isize
    // on both target architectures. The caller keeps all records live.
    let values = unsafe { slice::from_raw_parts(values, count as usize) };
    let values = values.iter().map(|value| {
        let name = if value.name.is_null() {
            &[][..]
        } else {
            // SAFETY: The NUL-terminated name remains readable through resolution.
            unsafe { CStr::from_ptr(value.name) }.to_bytes()
        };
        let bytes = if value.bytes.is_null() || value.size as usize > WIDTH {
            None
        } else {
            // SAFETY: The caller lends the indicated initialized payload.
            Some(unsafe { slice::from_raw_parts(value.bytes, value.size as usize) })
        };
        Constant {
            name,
            index: value.index,
            data_type: value.data_type,
            size: value.size,
            bytes,
        }
    });
    // SAFETY: The exclusive output array can contain uninitialized slots.
    let output = unsafe { &mut *bytes };
    match constants::resolve(&module, values, output) {
        Ok(bits) => {
            // SAFETY: The caller retains exclusive access to the two output words.
            unsafe { set.write(bits) };
            0
        }
        Err(error) => message.report(error),
    }
}

#[test]
fn stitching_and_constants() {
    // The reflection archive also sets cfg(test). Only the standalone
    // Rust harness owns the scripted LLVM module used by this workload.
    #[path = "ffi/tests.rs"]
    mod tests;

    tests::run();
}
