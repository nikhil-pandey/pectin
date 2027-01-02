//! Pi 5 expansion header workload from tests/pi/header_io.c at 0b0f89f6.
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

#[cfg(target_os = "macos")]
macro_rules! check {
    ($test:expr) => {
        if !$test {
            eprintln!("failed at {}: {}", line!(), stringify!($test));
            std::process::exit(1);
        }
    };
}

#[cfg(target_os = "macos")]
mod iokit;
#[cfg(target_os = "macos")]
#[path = "header_io/native.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "header_io/probe.rs"]
mod probe;
#[cfg(target_os = "macos")]
#[path = "header_io/uart.rs"]
mod uart;

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "macos")]
    {
        probe::run();
        std::process::ExitCode::SUCCESS
    }
    #[cfg(not(target_os = "macos"))]
    {
        eprintln!("header-io requires macOS and IOKit");
        std::process::ExitCode::from(2)
    }
}
