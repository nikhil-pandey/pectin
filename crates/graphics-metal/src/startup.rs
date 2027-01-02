//! Process admission before _MTLDevice initialization. The kernel's add-on
//! header supplies the shared bundle paths and device-factory symbols.
#![allow(
    unsafe_code,
    reason = "Metal device factory and QuartzCore settings ABI"
)]

use crate::diagnostics::Host;
use crate::diagnostics_ffi::Darwin;
use crate::loader::Library;
use crate::objc::Object;
use core::ffi::{CStr, c_char, c_void};
use core::mem::{offset_of, transmute};
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicBool, Ordering};

unsafe extern "C" {
    fn access(path: *const c_char, mode: i32) -> i32;
}

#[repr(C)]
struct Admission {
    device: Object,
    window_server: bool,
    proceed: bool,
}

const _: () = {
    assert!(size_of::<Admission>() == 16 && align_of::<Admission>() == 8);
    assert!(offset_of!(Admission, device) == 0);
    assert!(offset_of!(Admission, window_server) == 8);
    assert!(offset_of!(Admission, proceed) == 9);
};

/// # Safety
/// Supply the accelerator port and the four terminated paths or symbol names
/// from addon_slot.h. The factory must honor that header's device ABI.
// SAFETY: The Objective-C initializer receives the original object reference
// without an extra retain, or returns nil directly if this client opted out.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_device_start(
    port: u32,
    bundle: *const c_char,
    desktop: *const c_char,
    apps: *const c_char,
    application: *const c_char,
) -> Admission {
    let window_server = Darwin.program() == Some(c"WindowServer");
    let opt_out = if window_server {
        c"PECTIN_NO_METAL_WS"
    } else {
        c"PECTIN_NO_METAL_APP"
    };
    if Darwin.requested(opt_out) {
        return Admission {
            device: null_mut(),
            window_server,
            proceed: false,
        };
    }
    let mut device = null_mut();
    // SAFETY: Only applications check for the optional list. F_OK is zero.
    if window_server || unsafe { access(apps, 0) } == 0 {
        let name = if window_server { desktop } else { application };
        // SAFETY: Both paths come from the device's shared add-on interface.
        let library = unsafe { Library::open(CStr::from_ptr(bundle)) };
        // SAFETY: The selected symbol is terminated and belongs to this bundle.
        if let Some(address) = library.symbol(unsafe { CStr::from_ptr(name) }) {
            type Make = unsafe extern "C" fn(u32) -> Object;
            // SAFETY: Both factories accept the same Mach port and return an
            // Objective-C device or nil. The bundle stays loaded.
            device = unsafe { transmute::<*mut c_void, Make>(address)(port) };
        }
    }
    Admission {
        device,
        window_server,
        proceed: device.is_null(),
    }
}

/// The kernel announces HDR scaling so QuartzCore offers HDR modes. The
/// actual video tone mapping runs on the GPU. The option numbers are used
/// only if this QuartzCore reports the corresponding names.
// SAFETY: The device calls this before checking process admission. A
// non-null result is a static string for the existing public log.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_hdr_videos() -> *const c_char {
    static ATTEMPTED: AtomicBool = AtomicBool::new(false);
    if ATTEMPTED.swap(true, Ordering::AcqRel) {
        return null();
    }
    let library = Library::DEFAULT;
    let (Some(option), Some(value), Some(set_option), Some(set_value)) = (
        library.symbol(c"CAGetDebugOptionEnvVariableName"),
        library.symbol(c"CAGetDebugValueEnvVariableName"),
        library.symbol(c"CASetDebugOption"),
        library.symbol(c"CASetDebugValue"),
    ) else {
        return null();
    };
    const FORCED: u32 = 62;
    const WHICH: u32 = 65;
    const GPU: u32 = 2;
    type Name = unsafe extern "C" fn(u32) -> *const c_char;
    type Set = unsafe extern "C" fn(u32, u32);
    // SAFETY: The two QuartzCore getters return borrowed, terminated
    // environment names or null. Query both before checking either one.
    let (a, b) = unsafe {
        (
            transmute::<*mut c_void, Name>(option)(FORCED),
            transmute::<*mut c_void, Name>(value)(WHICH),
        )
    };
    // SAFETY: Both results are checked before borrowing their strings.
    let valid = unsafe {
        !a.is_null()
            && CStr::from_ptr(a) == c"CA_FORCE_PREFERRED_TONEMAP_ACCELERATOR"
            && !b.is_null()
            && CStr::from_ptr(b) == c"CA_PREFERRED_TONEMAP_ACCELERATOR"
    };
    if !valid {
        return c"QuartzCore has no setting for HDR videos on the GPU".as_ptr();
    }
    // SAFETY: The names match both indices. Set the accelerator before
    // enabling it, preserving the QuartzCore unsigned setter signatures.
    unsafe {
        transmute::<*mut c_void, Set>(set_value)(WHICH, GPU);
        transmute::<*mut c_void, Set>(set_option)(FORCED, 1);
    }
    null()
}
