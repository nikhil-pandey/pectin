//! Process-specific kern.hv_vmm_present from kernel/runtime/vmm_identity.{hpp,cpp}.
#![forbid(unsafe_code)]

#[cfg(any(test, target_os = "none"))]
use core::ffi::CStr;
use core::sync::atomic::{AtomicBool, Ordering};

pub struct Identity {
    bluetooth: AtomicBool,
}

impl Identity {
    pub const fn new() -> Self {
        Self {
            bluetooth: AtomicBool::new(false),
        }
    }

    // Published when registration starts, before allocating the UART service.
    pub fn enable_bluetooth(&self) {
        self.bluetooth.store(true, Ordering::Release);
    }

    #[cfg(any(test, target_os = "none"))]
    pub fn present(
        &self,
        self_name: impl FnOnce(&mut [u8; 32]),
        get_default: impl FnOnce(&CStr, &mut u32),
        handle_int: impl FnOnce(&mut i32) -> i32,
    ) -> i32 {
        let mut process = [0; 32];
        self_name(&mut process);
        let mut present = 0;
        if !native(&process, self.bluetooth.load(Ordering::Acquire)) {
            // PE_get_default leaves the zero-initialized word as the default
            // when the firmware property is absent.
            let mut value = 0;
            get_default(c"vmm-present", &mut value);
            present = i32::from(value != 0);
        }
        handle_int(&mut present)
    }
}

/// On 26B131 WindowServer composites virtual displays in RGBA16Float and
/// real displays in BGRA8, the format the HVS scans out. corebrightnessd
/// leaves brightness to the host in a VM. bluetoothd opens the UART only
/// on real hardware, once controller registration starts.
#[cfg(any(test, target_os = "none"))]
pub fn native(process: &[u8; 32], bluetooth: bool) -> bool {
    // Match the terminator too. Bytes after the process name are irrelevant.
    process.starts_with(b"WindowServer\0")
        || process.starts_with(b"corebrightnessd\0")
        || (bluetooth && process.starts_with(b"bluetoothd\0"))
}
