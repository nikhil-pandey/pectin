//! XNU rail publication from platform/bcm2712/vc_mailbox.cpp at 8f17b8e2.
#![allow(
    unsafe_code,
    reason = "XNU timestamps, dictionary lifetimes and governor scratch storage"
)]

use crate::pmic::{self, Rail};
use core::ffi::{CStr, c_char, c_void};
use core::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};
use pectin_platform_mailbox_channel::{Channel, Mailbox};

type Object = *mut c_void;

// SAFETY: XNU 26B131 signatures from kernel/runtime/darwin_abi.hpp.
unsafe extern "C" {
    fn kpi_clock_get_uptime(absolute: *mut u64);
    fn kpi_absolutetime_to_nanoseconds(absolute: u64, ns: *mut u64);
    fn kpi_IOService_getPlatform() -> Object;
    fn kpi_IORegistryEntry_setPropU64(
        entry: Object,
        key: *const c_char,
        value: u64,
        bits: u32,
    ) -> bool;
    fn kpi_IORegistryEntry_setPropBool(entry: Object, key: *const c_char, value: bool) -> bool;
    fn kpi_IORegistryEntry_setPropObj(entry: Object, key: *const c_char, value: Object) -> bool;
    fn kpi_OSDictionary_withCapacity(capacity: u32) -> Object;
    fn kpi_OSDictionary_setObject(dict: Object, key: *const c_char, value: Object) -> bool;
    fn kpi_OSNumber_withNumber(value: u64, bits: u32) -> Object;
    fn kpi_OSObject_release(object: Object);
}

static CORE_UV: AtomicU64 = AtomicU64::new(0);
static CORE_UA: AtomicU64 = AtomicU64::new(0);
static VALID: AtomicBool = AtomicBool::new(false);

/// Preserve the native acquire check followed by two relaxed loads. A later
/// publication may overlap a reader that has already observed a valid pair.
pub fn latest_pmic() -> Option<(u64, u64)> {
    VALID
        .load(Acquire)
        .then(|| (CORE_UV.load(Relaxed), CORE_UA.load(Relaxed)))
}

pub(crate) fn now_nsec() -> u64 {
    let (mut absolute, mut ns) = (0, 0);
    // SAFETY: Both outputs are initialized, independent stack words.
    unsafe {
        kpi_clock_get_uptime(&mut absolute);
        kpi_absolutetime_to_nanoseconds(absolute, &mut ns);
    }
    ns
}

fn report(start: u64, status: u32) {
    static LOGGED: AtomicBool = AtomicBool::new(false);
    // The governor is the sole caller.
    if LOGGED.load(Relaxed) {
        return;
    }
    LOGGED.store(true, Relaxed);
    let label = if status == 0 { c"ok" } else { c"unavailable" };
    let elapsed = now_nsec().wrapping_sub(start) / 1000;
    // SAFETY: The label is static and both integers occupy Darwin stack words.
    unsafe {
        pectin_kernel_iokit::log_words(
            c"[pectin:clock] pmic_read_adc: %s in %llu us (status %u)\n",
            &[label.as_ptr() as u64, elapsed, u64::from(status)],
        )
    }
}

fn rail_value(rail: Object, key: &CStr, value: u64) {
    // SAFETY: The caller owns this dictionary until all its fields are set.
    // Insertion retains the number on success. Always drop the creation retain.
    unsafe {
        let number = kpi_OSNumber_withNumber(value, 64);
        if !number.is_null() {
            kpi_OSDictionary_setObject(rail, key.as_ptr(), number);
            kpi_OSObject_release(number);
        }
    }
}

const _: () = assert!(pmic::RAILS.len() == 14);

fn publish(rails: &[Rail; pmic::RAILS.len()]) {
    let core = &rails[0];
    if core.paired {
        CORE_UV.store(core.reading.uv.into(), Relaxed);
        CORE_UA.store(core.reading.ua.into(), Relaxed);
    }
    VALID.store(core.paired, Release);

    // SAFETY: The platform expert is borrowed. Only successfully created
    // dictionaries are populated. Both setters retain on success and we
    // release each creation reference even if a setter fails.
    unsafe {
        let pe = kpi_IOService_getPlatform();
        if pe.is_null() {
            return;
        }
        if core.paired {
            kpi_IORegistryEntry_setPropU64(
                pe,
                c"Pi5CoreRailMicrovolts".as_ptr(),
                core.reading.uv.into(),
                64,
            );
            kpi_IORegistryEntry_setPropU64(
                pe,
                c"Pi5CoreRailMicroamps".as_ptr(),
                core.reading.ua.into(),
                64,
            );
        }
        kpi_IORegistryEntry_setPropBool(pe, c"Pi5CoreRailValid".as_ptr(), core.paired);

        let sample = kpi_OSDictionary_withCapacity(rails.len() as u32);
        if sample.is_null() {
            return;
        }
        for r in rails {
            let Some(name) = r.name else { continue };
            let rail = kpi_OSDictionary_withCapacity(3);
            if rail.is_null() {
                continue;
            }
            if r.reading.voltage {
                rail_value(rail, c"Microvolts", r.reading.uv.into());
            }
            if r.reading.current {
                rail_value(rail, c"Microamps", r.reading.ua.into());
            }
            if r.paired {
                rail_value(rail, c"Microwatts", r.power);
            }
            kpi_OSDictionary_setObject(sample, name.as_ptr(), rail);
            kpi_OSObject_release(rail);
        }
        kpi_IORegistryEntry_setPropObj(pe, c"Pi5PowerRails".as_ptr(), sample);
        kpi_OSObject_release(sample);
    }
}

fn sample_rails(
    channel: &impl Mailbox,
    buffer: &mut [u8; 1024],
    rails: &mut [Rail; pmic::RAILS.len()],
    report: impl FnOnce(u32),
) {
    pmic::sample(pmic::query(channel, buffer, report), rails)
}

// SAFETY: The sole governor thread owns its initialized 1024-byte scratch
// buffer. It enters without holding the mailbox lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_pmic_sample(channel: &Channel, buffer: &mut [u8; 1024]) {
    let mut rails = [Rail::EMPTY; pmic::RAILS.len()];
    let start = now_nsec();
    sample_rails(channel, buffer, &mut rails, |status| report(start, status));
    publish(&rails);
}

#[cfg(test)]
pub(crate) fn check_sample(channel: &impl Mailbox, index: usize, expected: pmic::Reading) {
    let mut text = [0; 1024];
    let mut samples = [Rail::EMPTY; pmic::RAILS.len()];
    sample_rails(channel, &mut text, &mut samples, |_| {});
    let sample = &samples[index];
    assert_eq!(sample.reading.uv, expected.uv);
    assert_eq!(sample.reading.ua, expected.ua);
    assert_eq!(sample.reading.voltage, expected.voltage);
    assert_eq!(sample.reading.current, expected.current);
    assert_eq!(sample.paired, expected.paired());
    assert_eq!(sample.power, expected.microwatts());
}
