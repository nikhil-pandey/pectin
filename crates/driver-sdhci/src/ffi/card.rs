//! Card detection and hotplug callbacks shared with native/card.hpp.
use core::mem::{align_of, offset_of, size_of};

use super::bus::Card;
use crate::card::{self, CardDetect, CardKey, Detection, Hotplug};
use crate::start;

#[repr(C)]
pub struct SlotOps {
    present: unsafe extern "C" fn() -> bool,
    absent: unsafe extern "C" fn() -> bool,
    sleep_ms: unsafe extern "C" fn(u32),
    announce: unsafe extern "C" fn(bool),
    lock: unsafe extern "C" fn(),
    unlock: unsafe extern "C" fn(bool),
}

const _: () = {
    assert!(size_of::<SlotOps>() == 48 && align_of::<SlotOps>() == 8);
    assert!(offset_of!(SlotOps, present) == 0 && offset_of!(SlotOps, absent) == 8);
    assert!(offset_of!(SlotOps, sleep_ms) == 16 && offset_of!(SlotOps, announce) == 24);
    assert!(offset_of!(SlotOps, lock) == 32 && offset_of!(SlotOps, unlock) == 40);
    assert!(size_of::<CardDetect>() == 1);
    assert!(size_of::<Detection>() == 3 && align_of::<Detection>() == 1);
    assert!(offset_of!(Detection, gpio) == 0 && offset_of!(Detection, observed) == 1);
    assert!(offset_of!(Detection, effective) == 2);
    assert!(size_of::<CardKey>() == 24 && align_of::<CardKey>() == 8);
    assert!(offset_of!(CardKey, cid) == 0 && offset_of!(CardKey, blocks) == 16);
};

struct Slot<'a> {
    ops: &'a SlotOps,
    card: &'a Card<'a>,
}

impl card::Slot for Slot<'_> {
    fn present(&self) -> bool {
        // SAFETY: The monitor retains the card-detect mapping through return.
        unsafe { (self.ops.present)() }
    }

    fn absent(&self) -> bool {
        // SAFETY: The same live pin is sampled independently for removal.
        unsafe { (self.ops.absent)() }
    }

    fn sleep_ms(&self, ms: u32) {
        // SAFETY: The monitor runs on its own thread outside the slot lock.
        unsafe { (self.ops.sleep_ms)(ms) }
    }

    fn announce(&self, retry: bool) {
        // SAFETY: The monitor logs the attempt by value.
        unsafe { (self.ops.announce)(retry) }
    }

    fn initialize(&self) -> bool {
        // SAFETY: The owner locks this slot and resets its new-media state.
        unsafe { (self.ops.lock)() };
        let online = start::initialize(self.card);
        // SAFETY: All transfers returned. Publish the result before unlocking.
        unsafe { (self.ops.unlock)(online) };
        online
    }
}

/// # Safety
/// Call from the unlocked monitor thread. Retain the slot, GPIO mapping and
/// immutable synchronous callback tables through all sleeps. The lock callback
/// must establish the controller and buffer contract of pectin_sdhci_initialize
/// until its paired unlock. No callback may unwind.
// SAFETY: hotplug_monitor_thread owns the slot check, with static tables for this controller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_hotplug(
    ops: &SlotOps,
    card: &Card<'_>,
    card_in: bool,
    failed_insert: bool,
) -> Hotplug {
    card::hotplug(&Slot { ops, card }, card_in, failed_insert)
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
