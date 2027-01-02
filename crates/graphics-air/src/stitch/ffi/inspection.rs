//! Read the bounded declaration table shared by the synthetic workload and
//! the Apple compiler checker. The renderer resolves constants directly.

use crate::llvm::Module;
use crate::metadata::SCALARS;
use crate::stitch::Error;
use crate::stitch::constants::{self, Declaration, NAME_MAX};
use crate::storage::diagnostic;
use core::mem::offset_of;

// Keep the original mf_air_fc_decl record, including bytes past the name,
// so the synthetic test can check the entire caller-supplied array.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct RawDeclaration {
    pub name: [u8; NAME_MAX],
    pub index: u32,
    pub data_type: u32,
    pub size: u32,
    pub required: i32,
}

const _: () = {
    assert!(size_of::<RawDeclaration>() == 80 && align_of::<RawDeclaration>() == 4);
    assert!(offset_of!(RawDeclaration, index) == 64);
    assert!(offset_of!(RawDeclaration, data_type) == 68);
    assert!(offset_of!(RawDeclaration, size) == 72);
    assert!(offset_of!(RawDeclaration, required) == 76);
};

pub(crate) fn type_size(data_type: u32) -> u32 {
    for &(_, dt, bytes) in SCALARS {
        if (dt..dt + 4).contains(&data_type) {
            return bytes * (data_type - dt + 1);
        }
    }
    0
}

pub(crate) fn read_declarations(
    input: &[u8],
    output: &mut [RawDeclaration],
    max: i32,
    error: &mut [u8],
) -> i32 {
    // SAFETY: This borrow owns the writable error slice throughout the call.
    let mut message = unsafe { diagnostic(error.as_mut_ptr().cast(), error.len()) };
    let Ok(module) = Module::parse(input) else {
        return message.report(Error::Constants(b"the AIR is not readable bitcode"));
    };
    let store = |index: usize, d: Declaration<'_>| {
        if index < max.max(0) as usize
            && let Some(record) = output.get_mut(index)
        {
            record.name[..d.name.len()].copy_from_slice(d.name);
            record.name[d.name.len()] = 0;
            record.index = d.index;
            record.data_type = d.data_type;
            record.size = d.size;
            record.required = i32::from(d.required);
        }
    };
    match constants::declarations(&module, store) {
        Ok(count) => count as i32,
        Err(error) => message.report(error),
    }
}

#[cfg(feature = "comparison")]
pub(crate) fn read_reply(
    input: &[u8],
    function: &core::ffi::CStr,
    error: &mut [u8],
) -> Option<Vec<u8>> {
    let mut data = core::ptr::null_mut();
    let mut length = 0;
    // SAFETY: All buffers and both output slots are disjoint and live for
    // this synchronous call. Only success transfers ownership of a reply.
    let rc = unsafe {
        super::stitch(
            input.as_ptr().cast(),
            input.len(),
            function.as_ptr(),
            &mut data,
            &mut length,
            error.as_mut_ptr().cast(),
            error.len(),
        )
    };
    if rc != 0 {
        return None;
    }
    // SAFETY: Success returns an initialized, malloc-owned reply. Copy its
    // bytes before returning the allocation to the same allocator.
    unsafe {
        let bytes = core::slice::from_raw_parts(data.cast(), length).to_vec();
        super::free(data);
        Some(bytes)
    }
}
