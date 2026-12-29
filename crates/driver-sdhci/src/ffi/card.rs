//! By-value observations and decisions shared with native/card.hpp.
use core::mem::{align_of, offset_of, size_of};

use crate::card::{self, CardDetect, CardKey, Detection};
const _: () = {
    assert!(size_of::<CardDetect>() == 1);
    assert!(size_of::<Detection>() == 3 && align_of::<Detection>() == 1);
    assert!(offset_of!(Detection, gpio) == 0 && offset_of!(Detection, observed) == 1);
    assert!(offset_of!(Detection, effective) == 2);
    assert!(size_of::<CardKey>() == 24 && align_of::<CardKey>() == 8);
    assert!(offset_of!(CardKey, cid) == 0 && offset_of!(CardKey, blocks) == 16);
};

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
