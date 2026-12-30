//! PSCI guest interface and diagnostic sampling from kernel/shim/{power,sampling}.h.

#![forbid(unsafe_code)]

// TF-A include/lib/psci/psci.h. Only the three forwarded calls are advertised.
pub const CPU_ON64: u64 = 0xc400_0003;
const SYSTEM_OFF: u64 = 0x8400_0008;
const SYSTEM_RESET: u64 = 0x8400_0009;
pub const INVALID_PARAMETERS: u64 = (-2_i64) as u64;

#[repr(u64)]
pub enum PowerDown {
    Off = SYSTEM_OFF,
    Reset = SYSTEM_RESET,
}

pub enum PowerCall {
    Reply(u64),
    Wake(u8),
    PowerDown(PowerDown),
    Unknown,
}

pub fn power_request(function: u64, argument: u64, count: u32) -> PowerCall {
    match function {
        0x8400_0000 => PowerCall::Reply(0x10001), // PSCI 1.1
        0x8400_000a => match argument {
            CPU_ON64 | SYSTEM_OFF | SYSTEM_RESET => PowerCall::Reply(0),
            _ => PowerCall::Reply(u64::MAX),
        },
        SYSTEM_OFF => PowerCall::PowerDown(PowerDown::Off),
        SYSTEM_RESET => PowerCall::PowerDown(PowerDown::Reset),
        CPU_ON64 => {
            let cpu = argument as u8;
            if cpu != 0 && u32::from(cpu) < count {
                PowerCall::Wake(cpu)
            } else {
                PowerCall::Reply(INVALID_PARAMETERS)
            }
        }
        _ => PowerCall::Unknown,
    }
}

pub fn wake_result(status: u64) -> u64 {
    // A CPU parked at the trampoline also receives SEV when firmware says ALREADY_ON.
    if status == (-4_i64) as u64 { 0 } else { status }
}

pub fn should_report(seen: &mut u16) -> bool {
    if *seen >= 256 {
        return false;
    }
    *seen += 1;
    seen.is_power_of_two()
}

#[cfg(test)]
mod tests;
