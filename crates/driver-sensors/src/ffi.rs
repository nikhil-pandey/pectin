//! Firmware cooling discovery and freestanding panic trap.
#![allow(unsafe_code, reason = "C linkage and the freestanding panic trap")]

use crate::fan::Config;
use pectin_platform_firmware::Tree;

/// # Safety
/// Lend a live firmware view and a separate, exclusively borrowed zeroed Config.
/// Keep the initialized firmware copy immutable throughout the call.
// SAFETY: cooling_policy.hpp passes the bounded firmware copy and a fresh local.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_discover(tree: Tree<'_>, config: &mut Config) {
    crate::cooling::discover(tree, config);
}

#[cfg(all(target_os = "none", feature = "native"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
