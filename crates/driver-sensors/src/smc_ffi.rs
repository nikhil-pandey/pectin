//! Selector 2 uses the native service's 80-byte input and output snapshots.
//! No IOKit object or user pointer crosses this boundary.
#![allow(
    unsafe_code,
    reason = "AppleSMC C linkage and synchronous record borrows"
)]

use crate::fan::Telemetry;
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
    assert!(Action::SetMode as u32 == 4 && Action::SetTarget as u32 == 5);
};

/// # Safety
/// Lend an immutable, initialized fan snapshot for the call.
// SAFETY: The native service supplies a private copy under the fan lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_smc_key_count(has_nvme: bool, fan: &Telemetry) -> u32 {
    Directory { has_nvme, fan }.count()
}

/// # Safety
/// Lend immutable fan and input snapshots and a disjoint zeroed output
/// record. The synchronous callbacks only read cached telemetry and may
/// neither unwind nor retain the PMIC outputs.
// SAFETY: uc_externalMethod uses separate stack records with the checked AppleSMC layout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_smc_command(
    has_nvme: bool,
    fan: &Telemetry,
    input: &Data,
    out: &mut Data,
    cached: extern "C" fn() -> u32,
    pmic: extern "C" fn(&mut u64, &mut u64) -> bool,
) -> Decision {
    Directory { has_nvme, fan }.command(
        input,
        out,
        || cached(),
        || {
            let (mut uv, mut ua) = (0, 0);
            pmic(&mut uv, &mut ua).then_some((uv, ua))
        },
    )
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
pub extern "C" fn pectin_smc_hid_temperature(id: u32, cached: extern "C" fn() -> u32) -> Decision {
    smc::hid_sensor(id, || cached())
}
