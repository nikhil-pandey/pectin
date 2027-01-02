//! IOUserClient arguments shared by GPIO and AppleSMC.
use core::ffi::c_void;
use core::mem::offset_of;

// The 26B131 IOExternalMethodArguments layout in kernel/runtime/darwin_abi.hpp.
#[repr(C)]
pub struct ExternalMethodArguments {
    pub version: u32,
    pub selector: u32,
    pub async_wake_port: u32,
    pub async_reference: *mut u64,
    pub async_reference_count: u32,
    pub scalar_input: *const u64,
    pub scalar_input_count: u32,
    pub input: *const u8,
    pub input_size: u32,
    pub input_descriptor: *mut c_void,
    pub scalar_output: *mut u64,
    pub scalar_output_count: u32,
    pub output: *mut u8,
    pub output_size: u32,
    pub output_descriptor: *mut c_void,
    pub maximum_size: u32,
}

const _: () = {
    assert!(
        size_of::<ExternalMethodArguments>() == 120 && align_of::<ExternalMethodArguments>() == 8
    );
    assert!(
        offset_of!(ExternalMethodArguments, async_wake_port) == 8
            && offset_of!(ExternalMethodArguments, scalar_input_count) == 40
    );
    assert!(
        offset_of!(ExternalMethodArguments, input) == 48
            && offset_of!(ExternalMethodArguments, input_size) == 56
    );
    assert!(
        offset_of!(ExternalMethodArguments, input_descriptor) == 64
            && offset_of!(ExternalMethodArguments, scalar_output_count) == 80
    );
    assert!(
        offset_of!(ExternalMethodArguments, output) == 88
            && offset_of!(ExternalMethodArguments, output_size) == 96
    );
    assert!(offset_of!(ExternalMethodArguments, output_descriptor) == 104);
};
