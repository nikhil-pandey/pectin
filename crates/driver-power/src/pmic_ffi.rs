//! C linkage and synchronous string borrows for native/pmic_policy.hpp.
#![allow(unsafe_code, reason = "C symbols and native mailbox string buffers")]

use core::ffi::{CStr, c_char};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::ptr;
use pectin_platform_mailbox_channel::{Channel, Mailbox};

use crate::pmic;

#[repr(C)]
pub struct Rail {
    name: *const c_char,
    power: u64,
    uv: u32,
    ua: u32,
    voltage: bool,
    current: bool,
    paired: bool,
}

const _: () = {
    assert!(size_of::<Rail>() == 32 && align_of::<Rail>() == 8);
    assert!(offset_of!(Rail, name) == 0 && offset_of!(Rail, power) == 8);
    assert!(offset_of!(Rail, uv) == 16 && offset_of!(Rail, ua) == 20);
    assert!(offset_of!(Rail, voltage) == 24 && offset_of!(Rail, current) == 25);
    assert!(offset_of!(Rail, paired) == 26 && pmic::RAILS.len() == 14);
};

/// # Safety
/// Lend a live unlocked channel, an initialized 1024-byte buffer and separate
/// storage for all 14 rails. The buffers are exclusive through return.
/// The synchronous logger may neither reenter nor unwind. Returned rail
/// names are immutable static strings or null.
// SAFETY: The governor owns both buffers and supplies its timing callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_pmic_sample(
    channel: &Channel,
    buffer: &mut [u8; 1024],
    out: &mut [MaybeUninit<Rail>; pmic::RAILS.len()],
    start: u64,
    report: extern "C" fn(u64, u32),
) {
    sample_rails(channel, buffer, out, |status| report(start, status));
}

fn sample_rails(
    channel: &impl Mailbox,
    buffer: &mut [u8; 1024],
    out: &mut [MaybeUninit<Rail>; pmic::RAILS.len()],
    report: impl FnOnce(u32),
) {
    let text = pmic::query(channel, buffer, report);
    for (slot, (name, reading)) in out.iter_mut().zip(pmic::sample(text)) {
        slot.write(Rail {
            name: name.map_or(ptr::null(), CStr::as_ptr),
            power: reading.microwatts(),
            uv: reading.uv,
            ua: reading.ua,
            voltage: reading.voltage,
            current: reading.current,
            paired: reading.paired(),
        });
    }
}

#[cfg(test)]
pub(crate) fn check_sample(channel: &impl Mailbox, index: usize, expected: pmic::Reading) {
    let mut text = [0; 1024];
    let mut samples = [const { MaybeUninit::<Rail>::zeroed() }; 14];
    sample_rails(channel, &mut text, &mut samples, |_| {});
    // SAFETY: Zero is valid for every field, and sampling writes complete records.
    let sample = unsafe { samples[index].assume_init_ref() };
    assert_eq!(sample.uv, expected.uv);
    assert_eq!(sample.ua, expected.ua);
    assert_eq!(sample.voltage, expected.voltage);
    assert_eq!(sample.current, expected.current);
    assert_eq!(sample.paired, expected.paired());
    assert_eq!(sample.power, expected.microwatts());
}
