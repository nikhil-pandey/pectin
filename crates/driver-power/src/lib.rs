//! Freestanding BCM2712 CPU frequency, PMIC telemetry, power button and ACT LED policies.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

#[cfg(any(test, target_os = "none"))]
mod button;
#[cfg(target_os = "none")]
mod button_service;
#[cfg(target_os = "none")]
pub use button_service::start_button;
mod clocks;
mod cpu_report;
mod dvfs;
#[cfg(test)]
mod dvfs_outputs;
mod led;
mod led_ffi;
mod pmic;
mod pmic_ffi;
#[cfg(test)]
mod tests;

#[cfg(all(target_os = "none", feature = "native"))]
#[panic_handler]
#[allow(unsafe_code, reason = "Freestanding kernel panic trap")]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}

pub use clocks::{avs_mapping, soc_temperature, start_clocks};
pub use led::{Config as LedConfig, discover as discover_led};
pub use led_ffi::{Hardware as LedHardware, Startup as LedStartup, start_led};
pub use pmic_ffi::latest_pmic;
