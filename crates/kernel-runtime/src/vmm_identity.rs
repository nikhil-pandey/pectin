//! Process-specific kern.hv_vmm_present policy from kernel/runtime/vmm_identity.hpp.
#![forbid(unsafe_code)]

/// On 26B131 WindowServer needs BGRA8 scanout and corebrightnessd drives
/// the display directly. bluetoothd needs the native UART once registration starts.
pub fn native(process: &[u8; 32], bluetooth: bool) -> bool {
    // Match the terminator too. Bytes after the process name are irrelevant.
    process.starts_with(b"WindowServer\0")
        || process.starts_with(b"corebrightnessd\0")
        || (bluetooth && process.starts_with(b"bluetoothd\0"))
}
