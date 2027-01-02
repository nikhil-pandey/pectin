//! Firmware clock operations use Hz. The ARM and V3D policy accepts configuration in MHz.

use crate::{display, property};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Range {
    pub low: u32,
    pub high: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Rates {
    pub arm: u32,
    pub v3d: u32,
}

impl Range {
    pub fn bounded_hz(self, mhz: u32) -> u32 {
        let hz = u64::from(mhz) * 1_000_000;
        let ceiling = if self.high == 0 { u32::MAX } else { self.high };
        if hz >= u64::from(ceiling) {
            ceiling
        } else {
            (hz as u32).max(self.low)
        }
    }

    // Zero at boot selects the firmware maximum. A later zero keeps the current request.
    pub fn requested(self, mhz: u32, current: u32, boot: bool) -> u32 {
        if mhz != 0 {
            self.bounded_hz(mhz)
        } else if boot {
            self.high
        } else {
            current
        }
    }
}

impl Rates {
    pub(crate) fn requested(self, arm: Range, v3d: Range, mhz: Self, boot: bool) -> Self {
        Self {
            arm: arm.requested(mhz.arm, self.arm, boot),
            v3d: v3d.requested(mhz.v3d, self.v3d, boot),
        }
    }

    // A zero result means read only. The governor owns ARM through thermal transitions.
    pub fn writes(self, hot: bool, governed: bool, arm: bool, v3d: bool) -> Self {
        let mut rates = self;
        if hot {
            rates.arm = rates.arm.min(2_400_000_000);
            rates.v3d = rates.v3d.min(800_000_000);
        }
        if !arm || governed {
            rates.arm = 0;
        }
        if !v3d {
            rates.v3d = 0;
        }
        rates
    }
}

pub(crate) const RATE: u32 = 0x30002;
pub(crate) const MAX_RATE: u32 = 0x30004;
pub(crate) const MEASURED: u32 = 0x30047;
const SET_STATE: u32 = 0x38001;
const SET_RATE: u32 = 0x38002;

/// Only display clock configuration requests select the stricter reply
/// checks. Measured rates follow the same rules for every clock.
pub(crate) fn request(
    tag: u32,
    id: u32,
    value: u32,
    skip_turbo: u32,
    send: impl FnMut(&mut [u32]) -> bool,
) -> Option<u32> {
    let checked = display::clock(id);
    match tag {
        RATE | MAX_RATE => property::query(tag, id, checked, send),
        MEASURED => property::query(tag, id, false, send),
        SET_STATE => {
            let mut words = [0, 0, 0, 0, 0, id, value, 0];
            property::single(&mut words, tag, 8, checked, send).then_some(words[6])
        }
        SET_RATE => {
            let mut words = [0, 0, 0, 0, 0, id, value, skip_turbo, 0];
            property::single(&mut words, tag, 12, checked, send).then_some(words[6])
        }
        _ => None,
    }
}
