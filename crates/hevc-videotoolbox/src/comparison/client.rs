//! engine.h table shared by the two scripted clients. The provider test supplies
//! a C engine, and the session test supplies a C provider.

use crate::engine_client::{Sand, Status};
use crate::sample_abi::Kept;
use core::ffi::{c_char, c_void};
use core::mem::{align_of, offset_of, size_of};

type Object = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Client {
    pub context: Object,
    pub take: unsafe extern "C" fn(Object, Object, &Sand, u32) -> Object,
    pub emit: unsafe extern "C" fn(Object, Object, Status, Object, bool),
    pub software_open: unsafe extern "C" fn(Object, *const Kept) -> Object,
    pub software_give: unsafe extern "C" fn(Object, *mut Kept, bool, bool),
    pub software_take: unsafe extern "C" fn(Object, Object, *mut Kept, &mut Status) -> Object,
    pub software_close: unsafe extern "C" fn(Object),
    pub note: unsafe extern "C" fn(*const c_char, i32),
}

const _: () = {
    assert!(size_of::<Client>() == 64 && align_of::<Client>() == 8);
    assert!(offset_of!(Client, take) == 8 && offset_of!(Client, emit) == 16);
    assert!(offset_of!(Client, software_open) == 24 && offset_of!(Client, software_give) == 32);
    assert!(offset_of!(Client, software_take) == 40 && offset_of!(Client, software_close) == 48);
    assert!(offset_of!(Client, note) == 56);
};
