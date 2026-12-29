//! Synchronous card setup callbacks from native/start.hpp.
use super::bus::Tuner;
use crate::bus;
use crate::start::{self, Identification, Port, PowerReport};
use core::mem::{align_of, offset_of, size_of};

#[repr(C)]
pub struct Ops {
    now: unsafe extern "C" fn() -> u64,
    delay: unsafe extern "C" fn(u32),
    failed: unsafe extern "C" fn(u32),
    report: unsafe extern "C" fn(&PowerReport),
    high_capacity: unsafe extern "C" fn(bool),
    switch_voltage: unsafe extern "C" fn() -> bool,
    voltage_ready: unsafe extern "C" fn(u32),
    time_left: unsafe extern "C" fn() -> bool,
    cid: unsafe extern "C" fn(&[u32; 4]),
    rca: unsafe extern "C" fn(u32),
    capacity: unsafe extern "C" fn(u64, u64),
    wide: unsafe extern "C" fn(),
    scr: unsafe extern "C" fn(&[u8; 8], bool),
    speed: unsafe extern "C" fn(u8),
}

const _: () = {
    assert!(size_of::<PowerReport>() == 32 && align_of::<PowerReport>() == 8);
    assert!(offset_of!(PowerReport, ms) == 0 && offset_of!(PowerReport, attempts) == 8);
    assert!(
        offset_of!(PowerReport, cmd55_failures) == 12
            && offset_of!(PowerReport, acmd41_failures) == 16
    );
    assert!(offset_of!(PowerReport, ocr) == 20 && offset_of!(PowerReport, v2) == 24);
    assert!(offset_of!(PowerReport, ready) == 25 && offset_of!(PowerReport, no_response) == 26);
    assert!(size_of::<Identification>() == 16 && align_of::<Identification>() == 4);
    assert!(offset_of!(Identification, cid3) == 0 && offset_of!(Identification, cid2) == 4);
    assert!(offset_of!(Identification, version) == 8 && offset_of!(Identification, ok) == 12);
    assert!(size_of::<Ops>() == 112 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, now) == 0 && offset_of!(Ops, delay) == 8);
    assert!(offset_of!(Ops, failed) == 16 && offset_of!(Ops, report) == 24);
    assert!(offset_of!(Ops, high_capacity) == 32 && offset_of!(Ops, switch_voltage) == 40);
    assert!(offset_of!(Ops, voltage_ready) == 48 && offset_of!(Ops, time_left) == 56);
    assert!(offset_of!(Ops, cid) == 64 && offset_of!(Ops, rca) == 72);
    assert!(offset_of!(Ops, capacity) == 80 && offset_of!(Ops, wide) == 88);
    assert!(offset_of!(Ops, scr) == 96 && offset_of!(Ops, speed) == 104);
};

struct Activation<'a> {
    ops: &'a Ops,
    tuner: &'a Tuner<'a>,
}

impl Port for Activation<'_> {
    fn tuner(&self) -> &impl bus::Tuner {
        self.tuner
    }

    fn now(&self) -> u64 {
        // SAFETY: The live platform timer reports microseconds by value.
        unsafe { (self.ops.now)() }
    }

    fn delay(&self, us: u32) {
        // SAFETY: The platform waits for a bounded interval.
        unsafe { (self.ops.delay)(us) }
    }

    fn failed(&self, index: u32) {
        // SAFETY: The native owner logs the current command under the slot lock.
        unsafe { (self.ops.failed)(index) }
    }

    fn report(&self, result: PowerReport) {
        // SAFETY: The native diagnostic borrows this report only during the call.
        unsafe { (self.ops.report)(&result) }
    }

    fn high_capacity(&self, enabled: bool) {
        // SAFETY: The paired controller publishes the addressing mode.
        unsafe { (self.ops.high_capacity)(enabled) }
    }

    fn switch_voltage(&self) -> bool {
        // SAFETY: CMD11 succeeded. The locked controller owns rails and timing.
        unsafe { (self.ops.switch_voltage)() }
    }

    fn voltage_ready(&self, ocr: u32) {
        // SAFETY: The controller reports the completed rail switch by value.
        unsafe { (self.ops.voltage_ready)(ocr) }
    }

    fn time_left(&self) -> bool {
        // SAFETY: The slot retains its pass start time until negotiation.
        unsafe { (self.ops.time_left)() }
    }

    fn cid(&self, words: &[u32; 4]) {
        // SAFETY: C++ copies exactly four initialized words before returning.
        unsafe { (self.ops.cid)(words) }
    }

    fn rca(&self, address: u32) {
        // SAFETY: The native owner records the relative card address by value.
        unsafe { (self.ops.rca)(address) }
    }

    fn capacity(&self, bytes: u64, blocks: u64) {
        // SAFETY: The locked controller records both sizes together.
        unsafe { (self.ops.capacity)(bytes, blocks) }
    }

    fn wide(&self) {
        // SAFETY: The controller mapping remains valid after ACMD6.
        unsafe { (self.ops.wide)() }
    }

    fn scr(&self, bytes: &[u8; 8], counted: bool) {
        // SAFETY: C++ copies exactly eight initialized bytes before returning.
        unsafe { (self.ops.scr)(bytes, counted) }
    }

    fn speed(&self, class: u8) {
        // SAFETY: The locked controller records the speed class by value.
        unsafe { (self.ops.speed)(class) }
    }
}

/// # Safety
/// The locked controller must retain both callback tables, its register
/// mapping and the activation context. Keep every callback synchronous
/// and non-throwing. Do not retain any command buffer or report.
// SAFETY: The native initialization pass retains the matching port through return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_identify(
    ops: &Ops,
    tuner: &Tuner<'_>,
    allow_1v8: bool,
) -> Identification {
    start::identify(&Activation { ops, tuner }, allow_1v8).unwrap_or_default()
}
