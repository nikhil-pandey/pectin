//! CYW43455 SDIO transport, firmware records and Wi-Fi protocol handling.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

mod apple;
mod apple_ffi;
#[cfg(target_os = "none")]
mod backplane;
#[cfg(target_os = "none")]
mod backplane_ffi;
#[cfg(target_os = "none")]
mod boot_ffi;
#[cfg(any(target_os = "none", native_wifi_link, test))]
mod control;
#[cfg(target_os = "none")]
mod dat1_ffi;
mod ffi;
mod firmware;
#[cfg(any(target_os = "none", native_wifi_link))]
mod link;
#[cfg(any(target_os = "none", native_wifi_link))]
mod link_command;
#[cfg(any(target_os = "none", native_wifi_link))]
mod link_ffi;
#[cfg(target_os = "none")]
pub use link_ffi::probe::probe;
#[cfg(native_wifi_link)]
mod link_host;
#[cfg(native_wifi_link)]
pub use link_host::run as run_link_fixture;
#[cfg(target_os = "none")]
mod notifications;
mod reports;
mod reports_ffi;
#[cfg(any(test, target_os = "none"))]
mod sdio;
#[cfg(target_os = "none")]
mod sdio_ffi;
#[cfg(any(test, target_os = "none"))]
mod sdio_host;
#[cfg(any(target_os = "none", test))]
mod skywalk;
#[cfg(target_os = "none")]
mod skywalk_ffi;
#[cfg(any(test, target_os = "none"))]
mod skywalk_packet;
mod station;
mod station_ffi;
#[cfg(target_os = "none")]
mod wcl_ffi;
#[cfg(any(test, target_os = "none", native_wifi_link))]
mod wipe;
mod worker;
#[cfg(any(test, all(target_os = "none", not(feature = "debug-station"))))]
mod wpa2;
#[cfg(any(test, all(target_os = "none", not(feature = "debug-station"))))]
mod wpa2_auth;
#[cfg(all(target_os = "none", not(feature = "debug-station")))]
mod wpa2_ffi;

#[cfg(test)]
mod tests;
