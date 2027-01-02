//! BCM2712 startup and live readings. Firmware handles one property per
//! lock interval. A failed read never prevents later fields from updating.
#![forbid(unsafe_code)]

use crate::clock::Range;
use crate::property;
use core::sync::atomic::{AtomicBool, Ordering::Acquire};
pub(crate) use pectin_platform_mailbox_channel::temperature;
use pectin_platform_mailbox_channel::{
    ARM, Channel, MEASURED, RATE, TEMPERATURE, V3D, clock::MAX_RATE,
};

const CORE: u32 = 4;
const EMMC2: u32 = 12;

const BOARD_REV: u32 = 0x10002;
const MIN_RATE: u32 = 0x30007;
const MAX_TEMPERATURE: u32 = 0x3000a;
const THROTTLED: u32 = 0x30046;

const _: () = {
    assert!(ARM == 3 && CORE == 4 && V3D == 5 && EMMC2 == 12);
    assert!(BOARD_REV == 0x10002 && MIN_RATE == 0x30007);
    assert!(MAX_TEMPERATURE == 0x3000a && MEASURED == 0x30047);
};

#[repr(C)]
pub struct Startup {
    pub arm: u32,
    pub measured: u32,
    pub v3d: u32,
    pub core: u32,
    pub emmc: u32,
    pub temperature: u32,
    pub maximum: u32,
    pub throttled: u32,
}

#[repr(C)]
pub struct Telemetry {
    pub revision: u32,
    pub arm: u32,
    pub arm_measured: u32,
    pub arm_max: u32,
    pub v3d: u32,
    pub v3d_measured: u32,
    pub v3d_max: u32,
    pub temperature: u32,
    pub throttled: u32,
}

// Keep an earlier board revision or clock limit on a failed exchange.
// Readings used only by the boot log start at zero on every probe.
pub fn probe(
    sender: &Channel,
    revision: &mut u32,
    arm: &mut Range,
    v3d: &mut Range,
    core_max: &mut u32,
) -> Startup {
    let mut words = [0; 7];
    if property::single(&mut words, BOARD_REV, 0, false, |w| sender.send(w)) {
        *revision = words[5];
    }
    let read = |tag, id| property::query(tag, id, false, |w| sender.send(w));
    let update = |slot: &mut u32, tag, id| {
        if let Some(value) = read(tag, id) {
            *slot = value;
        }
    };
    let arm_rate = read(RATE, ARM).unwrap_or_default();
    let measured = read(MEASURED, ARM).unwrap_or_default();
    update(&mut arm.low, MIN_RATE, ARM);
    update(&mut arm.high, MAX_RATE, ARM);
    let v3d_rate = read(RATE, V3D).unwrap_or_default();
    update(&mut v3d.low, MIN_RATE, V3D);
    update(&mut v3d.high, MAX_RATE, V3D);
    let core = read(RATE, CORE).unwrap_or_default();
    update(core_max, MAX_RATE, CORE);
    Startup {
        arm: arm_rate,
        measured,
        v3d: v3d_rate,
        core,
        emmc: read(RATE, EMMC2).unwrap_or_default(),
        temperature: read(TEMPERATURE, 0).unwrap_or_default(),
        maximum: read(MAX_TEMPERATURE, 0).unwrap_or_default(),
        throttled: read(THROTTLED, 0).unwrap_or_default(),
    }
}

/// The watchdog alone changes the thermal flag. Read it after sampling
/// temperature, then recheck before asking the caller to take the lock.
pub fn transition(
    avs: u32,
    current: &AtomicBool,
    send: impl FnMut(&mut [u32]) -> bool,
) -> Option<(u32, bool)> {
    let temp = temperature(avs, send)?;
    let hot = pectin_platform_firmware::clock_throttled(current.load(Acquire), temp);
    (hot != current.load(Acquire)).then_some((temp, hot))
}
