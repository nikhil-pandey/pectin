//! By-value observations and decisions shared with native/card.hpp.
use core::mem::{align_of, offset_of, size_of};

use crate::card::{self, CardDetect, CardKey, Detection, PowerRequest, PowerStatus, Recovery};
use crate::transfer::{self, Attempt, TransferPlan};

const _: () = {
    assert!(size_of::<Attempt>() == 2 && align_of::<Attempt>() == 1);
    assert!(offset_of!(Attempt, adma) == 0 && offset_of!(Attempt, retune) == 1);
    assert!(size_of::<TransferPlan>() == 7 && align_of::<TransferPlan>() == 1);
    assert!(offset_of!(TransferPlan, attempts) == 0 && offset_of!(TransferPlan, stop) == 6);
    assert!(size_of::<CardDetect>() == 1 && size_of::<Recovery>() == 1);
    assert!(size_of::<Detection>() == 3 && align_of::<Detection>() == 1);
    assert!(offset_of!(Detection, gpio) == 0 && offset_of!(Detection, observed) == 1);
    assert!(offset_of!(Detection, effective) == 2);
    assert!(size_of::<PowerRequest>() == 8 && align_of::<PowerRequest>() == 4);
    assert!(offset_of!(PowerRequest, argument) == 0 && offset_of!(PowerRequest, v2) == 4);
    assert!(size_of::<PowerStatus>() == 4 && align_of::<PowerStatus>() == 1);
    assert!(offset_of!(PowerStatus, ready) == 0 && offset_of!(PowerStatus, no_response) == 1);
    assert!(
        offset_of!(PowerStatus, high_capacity) == 2 && offset_of!(PowerStatus, switch_1v8) == 3
    );
    assert!(size_of::<CardKey>() == 24 && align_of::<CardKey>() == 8);
    assert!(offset_of!(CardKey, cid) == 0 && offset_of!(CardKey, blocks) == 16);
};

// SAFETY: The native driver retains all buffers and receives only the checked retry plan.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_attempts(
    can_adma: bool,
    blocks: u32,
    low_voltage: bool,
    mhz: u32,
) -> TransferPlan {
    transfer::attempts(can_adma, blocks, low_voltage, mhz)
}

// SAFETY: Only copies of the two checked card records cross the ABI.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_recover(
    attempt: u32,
    initialized: bool,
    original: CardKey,
    current: CardKey,
) -> Recovery {
    card::recover(attempt, initialized, original, current)
}

// SAFETY: The native sampler passes GPIO and controller observations by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_detect(
    input: bool,
    any_high: bool,
    all_high: bool,
    pulled_up: bool,
    present_state: u32,
    enabled: bool,
) -> Detection {
    card::detect(input, any_high, all_high, pulled_up, present_state, enabled)
}

// SAFETY: CMD8 status, its echo and the voltage permission are scalars.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_power_request(
    cmd8_ok: bool,
    echo: u32,
    allow_1v8: bool,
) -> PowerRequest {
    card::power_request(cmd8_ok, echo, allow_1v8)
}

// SAFETY: Native code owns the reply and passes the OCR and counters by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_power_status(
    ocr: u32,
    v2: bool,
    allow_1v8: bool,
    attempts: u32,
    cmd55_failures: u32,
) -> PowerStatus {
    card::power_status(ocr, v2, allow_1v8, attempts, cmd55_failures)
}
