//! Selector 2 uses the native service's 80-byte input and output snapshots.
//! The client address is an opaque identity. No user pointers cross this boundary.
#![allow(
    unsafe_code,
    reason = "AppleSMC C linkage and synchronous record borrows"
)]

use crate::fan::{RequestResult, Telemetry};
use crate::fan_driver;
use crate::smc::{self, Action, Data, Decision, Directory};
use core::mem::{align_of, offset_of, size_of};

const _: () = {
    assert!(size_of::<Data>() == 80 && align_of::<Data>() == 4);
    assert!(offset_of!(Data, size) == 28 && offset_of!(Data, data_type) == 32);
    assert!(offset_of!(Data, attributes) == 36 && offset_of!(Data, result) == 40);
    assert!(offset_of!(Data, command) == 42 && offset_of!(Data, index) == 44);
    assert!(offset_of!(Data, bytes) == 48);
    assert!(size_of::<Decision>() == 8 && align_of::<Decision>() == 4);
    assert!(offset_of!(Decision, value) == 4);
    assert!(Action::Done as u32 == 0 && Action::BadArgument as u32 == 1);
    assert!(Action::ReadSoc as u32 == 2 && Action::ReadNvme as u32 == 3);
    assert!(size_of::<Command>() == 8 && offset_of!(Command, status) == 4);
    assert!(size_of::<Keys>() == 8 && offset_of!(Keys, active) == 4);
};

#[repr(C)]
pub(crate) struct Keys {
    count: u32,
    active: bool,
}

#[repr(C)]
pub(crate) struct Command {
    action: Action,
    status: i32,
}

fn cached_temperature() -> u32 {
    let mut fan = Telemetry::default();
    fan_driver::telemetry(&mut fan);
    fan.temp_millic
}

// SAFETY: The callback only reads the native NVMe controller's online flag.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_smc_key_count(online: extern "C" fn() -> bool) -> Keys {
    let mut fan = Telemetry::default();
    fan_driver::telemetry(&mut fan);
    let count = Directory {
        has_nvme: online(),
        fan: &fan,
    }
    .count();
    Keys {
        count,
        active: fan.active,
    }
}

/// # Safety
/// Supply the calling client's identity, immutable input and a disjoint zeroed
/// output. Native readers must not unwind or retain the PMIC outputs.
// SAFETY: uc_externalMethod uses separate stack records with the checked AppleSMC layout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_smc_command(
    client: usize,
    input: &Data,
    out: &mut Data,
    online: extern "C" fn() -> bool,
    pmic: extern "C" fn(&mut u64, &mut u64) -> bool,
) -> Command {
    let mut fan = Telemetry::default();
    fan_driver::telemetry(&mut fan);
    let decision = Directory {
        has_nvme: online(),
        fan: &fan,
    }
    .command(input, out, cached_temperature, || {
        let (mut uv, mut ua) = (0, 0);
        pmic(&mut uv, &mut ua).then_some((uv, ua))
    });
    // IOReturn values are checked against darwin_abi.hpp in smc_pi5.cpp.
    let status: u32 = match decision.action {
        Action::ReadSoc | Action::ReadNvme => {
            return Command {
                action: decision.action,
                status: 0,
            };
        }
        Action::Done => 0,
        Action::BadArgument => 0xe000_02c2,
        Action::SetMode | Action::SetTarget => {
            let mode = matches!(decision.action, Action::SetMode);
            match fan_driver::request(client, mode, decision.value) {
                RequestResult::Success => 0,
                RequestResult::Denied => 0xe000_02c1,
                RequestResult::Busy => 0xe000_02d5,
                RequestResult::Invalid => 0xe000_02c2,
                RequestResult::Unavailable => 0xe000_02d8,
            }
        }
    };
    Command {
        action: Action::Done,
        status: status as i32,
    }
}

/// # Safety
/// Supply the requested live sensor and its driver result. For AppleSMC
/// exclusively lend the same output record again. HID passes null.
// SAFETY: The native owner retains both reply types until the read completes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_smc_reading(
    out: Option<&mut Data>,
    source: Action,
    millic: u32,
    available: bool,
) -> i32 {
    smc::finish_temperature(out, source, millic, available)
}

// SAFETY: The synchronous callback only snapshots the current fan temperature.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_smc_hid_temperature(id: u32) -> Decision {
    smc::hid_sensor(id, cached_temperature)
}
