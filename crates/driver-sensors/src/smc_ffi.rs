//! Selector 2 uses the native service's 80-byte input and output snapshots.
//! No IOKit object or user pointer crosses this boundary.
#![allow(
    unsafe_code,
    reason = "AppleSMC C linkage and synchronous record borrows"
)]

use crate::fan::Telemetry;
use crate::smc::{self, Action, Data, Decision, Directory, Key, Keys, Kind};
use core::mem::{align_of, offset_of, size_of};

const _: () = {
    assert!(size_of::<Data>() == 80 && align_of::<Data>() == 4);
    assert!(offset_of!(Data, size) == 28 && offset_of!(Data, data_type) == 32);
    assert!(offset_of!(Data, attributes) == 36 && offset_of!(Data, result) == 40);
    assert!(offset_of!(Data, command) == 42 && offset_of!(Data, index) == 44);
    assert!(offset_of!(Data, bytes) == 48);
    assert!(size_of::<Decision>() == 8 && align_of::<Decision>() == 4);
    assert!(offset_of!(Decision, value) == 4);
    assert!(size_of::<Key>() == 16 && align_of::<Key>() == 4);
    assert!(offset_of!(Key, data_type) == 4 && offset_of!(Key, size) == 8);
    assert!(offset_of!(Key, kind) == 12 && offset_of!(Key, require_nvme) == 13);
    assert!(offset_of!(Key, require_fan) == 14);
    assert!(Kind::KeyCount as u8 == 0 && Kind::SocTempFlt as u8 == 1);
    assert!(Kind::SocTempSp78 as u8 == 2 && Kind::NvmeTempFlt as u8 == 3);
    assert!(Kind::VddCoreVolt as u8 == 4 && Kind::VddCoreCurr as u8 == 5);
    assert!(Kind::FanNum as u8 == 6 && Kind::FanActualRpm as u8 == 7);
    assert!(Kind::FanTargetRpm as u8 == 8 && Kind::FanMode as u8 == 9);
};

/// # Safety
/// Lend the immutable, initialized key table and fan snapshot for this call.
/// All bool and Kind fields must be valid.
// SAFETY: The adapter supplies the checked smc_keys.hpp table and a private snapshot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_smc_key_count(keys: &Keys, has_nvme: bool, fan: &Telemetry) -> u32 {
    Directory {
        keys,
        has_nvme,
        fan,
    }
    .count()
}

/// # Safety
/// Inputs must satisfy pectin_smc_key_count. Lend an immutable input snapshot
/// and a disjoint zeroed output record, exclusive for the duration of this call.
// SAFETY: uc_externalMethod uses separate stack records with the checked AppleSMC layout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_smc_command(
    keys: &Keys,
    has_nvme: bool,
    fan: &Telemetry,
    input: &Data,
    out: &mut Data,
) -> Decision {
    Directory {
        keys,
        has_nvme,
        fan,
    }
    .command(input, out)
}

/// # Safety
/// Exclusively lend the same output record and pass its returned Action.
// SAFETY: The native dispatch completes one pending hardware reading synchronously.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_smc_reading(
    out: &mut Data,
    action: Action,
    value: u64,
    available: bool,
) {
    out.reading(action, value, available);
}

// SAFETY: The SMC service passes millidegrees Celsius by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_smc_temperature_valid(millic: u32) -> bool {
    smc::temperature_valid(millic)
}

// SAFETY: The HID service passes a scalar and receives zero or a positive Q16.16 level.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_smc_hid_temperature(millic: u32) -> i32 {
    smc::hid_temperature(millic)
}
