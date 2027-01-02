//! BCM2712 VideoCore property transport shared by the mailbox, RTC and sensor drivers.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod channel;
mod transport;

pub use channel::{Channel, Mailbox, Reply, Sender};

#[cfg(all(feature = "simulation", not(target_os = "none")))]
pub use channel::simulation::Simulated;

pub const TEMPERATURE: u32 = 0x30006;

/// Sensors and the watchdog prefer a valid AVS sample. The startup and
/// telemetry records above always use the firmware temperature instead.
pub fn temperature(avs: u32, mut send: impl FnMut(&mut [u32]) -> bool) -> Option<u32> {
    if avs & 0x400 != 0 {
        let milli_c = 450_000 - 550 * (avs & 0x3ff) as i32;
        if (1..150_000).contains(&milli_c) {
            return Some(milli_c as u32);
        }
    }
    // Unchecked property::query(TEMPERATURE, 0) at 50e0de94. The original
    // exchange accepts transport success without a separate tag status.
    let mut words = [32, 0, TEMPERATURE, 8, 4, 0, 0, 0];
    send(&mut words).then_some(words[6])
}
