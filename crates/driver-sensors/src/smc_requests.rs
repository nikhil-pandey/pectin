//! AppleSMC selector 2 snapshots and synchronous temperature requests.
#![forbid(unsafe_code)]

use crate::fan::{RequestResult, Telemetry};
use crate::fan_driver;
use crate::smc::{self, Action, Data, Directory};
use crate::smc_service::{nvme_available, read_nvme};
use core::mem::{align_of, offset_of, size_of};

const _: () = {
    assert!(size_of::<Data>() == 80 && align_of::<Data>() == 4);
    assert!(offset_of!(Data, size) == 28 && offset_of!(Data, data_type) == 32);
    assert!(offset_of!(Data, attributes) == 36 && offset_of!(Data, result) == 40);
    assert!(offset_of!(Data, command) == 42 && offset_of!(Data, index) == 44);
    assert!(offset_of!(Data, bytes) == 48);
};

fn cached_temperature() -> u32 {
    let mut fan = Telemetry::default();
    fan_driver::telemetry(&mut fan);
    fan.temp_millic
}

pub(crate) fn key_count() -> (u32, bool) {
    let mut fan = Telemetry::default();
    fan_driver::telemetry(&mut fan);
    let count = Directory {
        has_nvme: nvme_available(),
        fan: &fan,
    }
    .count();
    (count, fan.active)
}

fn live(action: Action, out: Option<&mut Data>) -> i32 {
    let reading = match action {
        Action::ReadSoc => pectin_driver_power::soc_temperature(),
        Action::ReadNvme => read_nvme(),
        _ => return 0,
    };
    smc::finish_temperature(out, action, reading.unwrap_or_default(), reading.is_some())
}

pub(crate) fn command(client: usize, input: &Data, out: &mut Data) -> i32 {
    let mut fan = Telemetry::default();
    fan_driver::telemetry(&mut fan);
    let directory = Directory {
        has_nvme: nvme_available(),
        fan: &fan,
    };
    let decision = directory.command(
        input,
        out,
        cached_temperature,
        pectin_driver_power::latest_pmic,
    );
    // Keep the IOReturn values from darwin_abi.hpp. The live read starts
    // only after directory lookup has released the fan lock.
    let status: u32 = match decision.action {
        Action::ReadSoc | Action::ReadNvme => {
            live(decision.action, Some(out));
            0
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
    status as i32
}

pub(crate) fn hid_temperature(id: u32) -> i32 {
    let decision = smc::hid_sensor(id, cached_temperature);
    match decision.action {
        Action::Done => decision.value as i32,
        action => live(action, None),
    }
}
