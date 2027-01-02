//! Synchronous card setup callbacks from native/start.hpp.
use super::bus::{Card, Selection};
use crate::start::{self, Identification, ModeRequest, Port, PowerReport};
use core::ffi::{CStr, c_void};
use core::mem::{align_of, offset_of, size_of};
use pectin_platform_bcm2712::aon::Bank;

#[repr(C)]
pub struct Ops {
    now: unsafe extern "C" fn() -> u64,
    delay: unsafe extern "C" fn(u32),
    failed: unsafe extern "C" fn(u32),
    report: unsafe extern "C" fn(&PowerReport),
    high_capacity: unsafe extern "C" fn(bool),
    enable_voltage: unsafe extern "C" fn(u32) -> bool,
    voltage_ready: unsafe extern "C" fn(u32),
    cid: unsafe extern "C" fn(&[u32; 4]),
    rca: unsafe extern "C" fn(u32),
    capacity: unsafe extern "C" fn(u64, u64),
    wide: unsafe extern "C" fn(),
    scr: unsafe extern "C" fn(&[u8; 8], bool),
    speed: unsafe extern "C" fn(u8),
    disable_uhs: unsafe extern "C" fn() -> bool,
    begin_pass: unsafe extern "C" fn(bool),
    mode_request: unsafe extern "C" fn(*mut c_void) -> ModeRequest,
    publish: unsafe extern "C" fn(*mut c_void, Identification, Selection),
    report_retry: unsafe extern "C" fn(bool),
    disable_slot: unsafe extern "C" fn() -> bool,
    finish: unsafe extern "C" fn(bool, u64),
    rails: unsafe extern "C" fn() -> *const Bank,
    stop_clock: unsafe extern "C" fn(&mut u32) -> bool,
    reset_slot: unsafe extern "C" fn() -> bool,
}

const _: () = {
    assert!(size_of::<PowerReport>() == 32 && align_of::<PowerReport>() == 8);
    assert!(offset_of!(PowerReport, ms) == 0 && offset_of!(PowerReport, attempts) == 8);
    assert!(
        offset_of!(PowerReport, cmd55_failures) == 12
            && offset_of!(PowerReport, acmd41_failures) == 16
    );
    assert!(offset_of!(PowerReport, ocr) == 20 && offset_of!(PowerReport, v2) == 24);
    assert!(offset_of!(PowerReport, ready) == 25);
    assert!(size_of::<Identification>() == 12 && align_of::<Identification>() == 4);
    assert!(offset_of!(Identification, cid3) == 0 && offset_of!(Identification, cid2) == 4);
    assert!(offset_of!(Identification, version) == 8);
    assert!(size_of::<ModeRequest>() == 12 && align_of::<ModeRequest>() == 4);
    assert!(offset_of!(ModeRequest, requested) == 0 && offset_of!(ModeRequest, speed_limit) == 4);
    assert!(offset_of!(ModeRequest, low_voltage) == 8);
    assert!(size_of::<Ops>() == 184 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, now) == 0 && offset_of!(Ops, delay) == 8);
    assert!(offset_of!(Ops, failed) == 16 && offset_of!(Ops, report) == 24);
    assert!(offset_of!(Ops, high_capacity) == 32 && offset_of!(Ops, enable_voltage) == 40);
    assert!(offset_of!(Ops, voltage_ready) == 48 && offset_of!(Ops, cid) == 56);
    assert!(offset_of!(Ops, rca) == 64 && offset_of!(Ops, capacity) == 72);
    assert!(offset_of!(Ops, wide) == 80 && offset_of!(Ops, scr) == 88);
    assert!(offset_of!(Ops, speed) == 96 && offset_of!(Ops, disable_uhs) == 104);
    assert!(offset_of!(Ops, begin_pass) == 112 && offset_of!(Ops, mode_request) == 120);
    assert!(offset_of!(Ops, publish) == 128 && offset_of!(Ops, report_retry) == 136);
    assert!(offset_of!(Ops, disable_slot) == 144 && offset_of!(Ops, finish) == 152);
    assert!(offset_of!(Ops, rails) == 160 && offset_of!(Ops, stop_clock) == 168);
    assert!(offset_of!(Ops, reset_slot) == 176);
};

impl Ops {
    fn set_rails(&self, vcc: bool, low_voltage: bool) {
        const IO_1V8: u32 = 1 << 3;
        const VCC_ENABLE: u32 = 1 << 4;
        const RAILS: u32 = IO_1V8 | VCC_ENABLE;
        // SAFETY: The locked controller returns its static bank only while
        // the 4 KiB AON window is mapped. Failure skips both register writes.
        let Some(bank) = (unsafe { (self.rails)().as_ref() }) else {
            return;
        };
        // SAFETY: The mapping and the shared lock slot outlive this operation.
        let gpio = unsafe { bank.mapped() };
        // Match gio_set_sd_rails. Take the lock separately for each register.
        gpio.outputs(RAILS);
        let io = if low_voltage { IO_1V8 } else { 0 };
        let supply = if vcc { VCC_ENABLE } else { 0 };
        gpio.write_data(RAILS, io | supply);
    }

    pub(super) fn power_off(&self) {
        // SAFETY: The slot owner gates the clock and clears both host controls
        // before relinquishing the rails. An unmapped controller does neither.
        if unsafe { (self.disable_slot)() } {
            self.set_rails(false, false);
        }
    }
}

/// # Safety
/// Call with exclusive slot ownership or before publication. Keep the host
/// and AON mappings, lock slot and non-throwing callbacks live through return.
// SAFETY: Native initial discovery and removal use the same shutdown.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_sdhci_power_off(ops: &Ops) {
    ops.power_off();
}

impl Port for Card<'_> {
    fn now(&self) -> u64 {
        // SAFETY: The live platform timer reports microseconds by value.
        unsafe { (self.start.now)() }
    }

    fn delay(&self, us: u32) {
        // SAFETY: The platform waits for a bounded interval.
        unsafe { (self.start.delay)(us) }
    }

    fn failed(&self, index: u32) {
        // SAFETY: The native owner logs the current command under the slot lock.
        unsafe { (self.start.failed)(index) }
    }

    fn report(&self, result: PowerReport) {
        // SAFETY: The native diagnostic borrows this report only during the call.
        unsafe { (self.start.report)(&result) }
    }

    fn high_capacity(&self, enabled: bool) {
        // SAFETY: The paired controller publishes the addressing mode.
        unsafe { (self.start.high_capacity)(enabled) }
    }

    fn switch_voltage(&self) -> bool {
        let mut clock = 0;
        // SAFETY: After CMD11 the locked controller stops SDCLK, saves its
        // original value and waits for all four data lines to go low.
        if !unsafe { (self.start.stop_clock)(&mut clock) } {
            return false;
        }
        self.start.set_rails(true, true);
        // SAFETY: Use the same slot and saved clock to enable 1.8 V signaling.
        unsafe { (self.start.enable_voltage)(clock) }
    }

    fn voltage_ready(&self, ocr: u32) {
        // SAFETY: The controller reports the completed rail switch by value.
        unsafe { (self.start.voltage_ready)(ocr) }
    }

    fn cid(&self, words: &[u32; 4]) {
        // SAFETY: C++ copies exactly four initialized words before returning.
        unsafe { (self.start.cid)(words) }
    }

    fn rca(&self, address: u32) {
        // SAFETY: The native owner records the relative card address by value.
        unsafe { (self.start.rca)(address) }
    }

    fn capacity(&self, bytes: u64, blocks: u64) {
        // SAFETY: The locked controller records both sizes together.
        unsafe { (self.start.capacity)(bytes, blocks) }
    }

    fn wide(&self) {
        // SAFETY: The controller mapping remains valid after ACMD6.
        unsafe { (self.start.wide)() }
    }

    fn scr(&self, bytes: &[u8; 8], counted: bool) {
        // SAFETY: C++ copies exactly eight initialized bytes before returning.
        unsafe { (self.start.scr)(bytes, counted) }
    }

    fn speed(&self, class: u8) {
        // SAFETY: The locked controller records the speed class by value.
        unsafe { (self.start.speed)(class) }
    }

    fn disable_uhs(&self) -> bool {
        // SAFETY: The platform reads the boot argument by value.
        unsafe { (self.start.disable_uhs)() }
    }

    fn begin_pass(&self, allow_1v8: bool) -> bool {
        // SAFETY: The serialized slot initializes the PHY and clears host power.
        unsafe { (self.start.begin_pass)(allow_1v8) };
        self.start.set_rails(false, false);
        self.delay(25_000);
        self.start.set_rails(true, false);
        self.delay(25_000);
        // SAFETY: The same controller resets after both settling intervals.
        unsafe { (self.start.reset_slot)() }
    }

    fn mode_request(&self) -> ModeRequest {
        // SAFETY: The paired controller returns the current pass settings.
        unsafe { (self.start.mode_request)(self.context) }
    }

    fn publish(&self, id: Identification, name: Option<&'static CStr>, mhz: u32) {
        let selection = Selection {
            name: name.map_or(core::ptr::null(), CStr::as_ptr),
            mhz,
        };
        // SAFETY: The locked slot receives copies and a nullable static name.
        unsafe { (self.start.publish)(self.context, id, selection) }
    }

    fn report_retry(&self, no_response: bool) {
        // SAFETY: The platform logs only the current decision.
        unsafe { (self.start.report_retry)(no_response) }
    }

    fn power_off(&self) {
        self.start.power_off();
    }

    fn finish(&self, ok: bool, ms: u64) {
        // SAFETY: The diagnostic receives the outcome and elapsed time by value.
        unsafe { (self.start.finish)(ok, ms) }
    }
}

/// # Safety
/// Hold the slot lock and retain the immutable callback tables, their paired
/// context, register mapping and controller buffers through all passes.
/// Keep callbacks synchronous and non-throwing. Never retain command or
/// transfer inputs. Each verification read must satisfy pectin_sdhci_issue's
/// mapping requirements, with room for a 2 KiB snapshot at byte 4096.
// SAFETY: The native slot owns the mapping and the controller through return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_initialize(card: &Card<'_>) -> bool {
    start::initialize(card)
}
