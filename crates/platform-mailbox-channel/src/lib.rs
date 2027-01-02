//! BCM2712 VideoCore property transport and shared clock requests.
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod channel;
pub mod clock;
pub mod display;
pub mod property;
mod transport;

pub use channel::{Channel, Mailbox, Reply, Sender};

#[cfg(all(feature = "simulation", not(target_os = "none")))]
pub use channel::simulation::Simulated;

pub const ARM: u32 = 3;
pub const V3D: u32 = 5;
pub const TEMPERATURE: u32 = 0x30006;
pub const RATE: u32 = 0x30002;
pub const MEASURED: u32 = 0x30047;
const THROTTLED: u32 = 0x30046;

/// Sensors and the watchdog prefer a valid AVS sample. The startup and
/// telemetry records above always use the firmware temperature instead.
pub fn temperature(avs: u32, mut send: impl FnMut(&mut [u32]) -> bool) -> Option<u32> {
    if avs & 0x400 != 0 {
        let milli_c = 450_000 - 550 * (avs & 0x3ff) as i32;
        if (1..150_000).contains(&milli_c) {
            return Some(milli_c as u32);
        }
    }
    query(TEMPERATURE, 0, &mut send)
}

fn query(tag: u32, id: u32, send: &mut impl FnMut(&mut [u32]) -> bool) -> Option<u32> {
    // Unchecked property::query at 50e0de94. The original
    // exchange accepts transport success without a separate tag status.
    let mut words = [32, 0, tag, 8, 4, id, 0, 0];
    send(&mut words).then_some(words[6])
}

pub struct Readings {
    pub arm: u32,
    pub arm_measured: u32,
    pub v3d: u32,
    pub v3d_measured: u32,
    pub temperature: u32,
    pub throttled: u32,
}

/// Live clock and temperature snapshot. Always issue all six requests in order
/// when ready, including when the GPU reporter needs only two readings.
pub fn readings(mut send: impl FnMut(&mut [u32]) -> bool, ready: bool) -> Readings {
    let mut read = |tag, id| {
        if ready {
            query(tag, id, &mut send).unwrap_or_default()
        } else {
            0
        }
    };
    Readings {
        arm: read(RATE, ARM),
        arm_measured: read(MEASURED, ARM),
        v3d: read(RATE, V3D),
        v3d_measured: read(MEASURED, V3D),
        temperature: read(TEMPERATURE, 0),
        throttled: read(THROTTLED, 0),
    }
}
