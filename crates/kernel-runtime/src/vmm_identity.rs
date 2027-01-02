//! Process-specific kern.hv_vmm_present policy from kernel/runtime/vmm_identity.hpp.
#![forbid(unsafe_code)]

/// On 26B131 WindowServer composites virtual displays in RGBA16Float and
/// real displays in BGRA8, the format the HVS scans out. corebrightnessd
/// leaves brightness to the host in a VM. bluetoothd opens the UART only
/// on real hardware, once controller registration starts.
pub fn native(process: &[u8; 32], bluetooth: bool) -> bool {
    // Match the terminator too. Bytes after the process name are irrelevant.
    process.starts_with(b"WindowServer\0")
        || process.starts_with(b"corebrightnessd\0")
        || (bluetooth && process.starts_with(b"bluetoothd\0"))
}
