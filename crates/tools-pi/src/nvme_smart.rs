//! Read-only macOS SMART check from tests/pi/nvme_smart.c at 0b0f89f6.
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

#[cfg(target_os = "macos")]
mod iokit;
#[cfg(target_os = "macos")]
#[path = "nvme_smart/native.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "nvme_smart/report.rs"]
mod report;

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "macos")]
    return report::run();
    #[cfg(not(target_os = "macos"))]
    {
        eprintln!("nvme-smart requires macOS and IOKit");
        std::process::ExitCode::from(2)
    }
}
