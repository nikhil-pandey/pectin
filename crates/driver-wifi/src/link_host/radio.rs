//! The simulated bus, time source and DAT1 state used by cyw43455_link.cpp.
//! One test thread owns the radio. No borrow spans a native driver call.
#![allow(
    unsafe_code,
    reason = "native SDIO methods and synchronous FIFO buffers"
)]

use super::firmware::Firmware;
use core::cell::{Cell, RefCell};
use core::ffi::c_void;
use core::mem::MaybeUninit;
use std::thread_local;

const TRANSPORT_LIMIT_US: u64 = 7_000_000;
pub(super) const INTERRUPT_SLOTS: u32 = 128;

thread_local! {
    static RADIO: RefCell<Firmware> = RefCell::new(Firmware::default());
    static CLOCK: Cell<u64> = const { Cell::new(0) };
    static REGISTRATIONS: Cell<u32> = const { Cell::new(0) };
}

pub(super) fn with<T>(f: impl FnOnce(&mut Firmware) -> T) -> T {
    RADIO.with_borrow_mut(f)
}

pub(super) fn reset_registrations() {
    REGISTRATIONS.set(0);
}

pub(super) fn registrations() -> u32 {
    REGISTRATIONS.get()
}

pub(super) fn register() -> bool {
    let used = registrations();
    if used == INTERRUPT_SLOTS {
        return false;
    }
    REGISTRATIONS.set(used + 1);
    true
}

pub(super) fn now() -> u64 {
    CLOCK.get()
}

fn advance(us: u64) -> u64 {
    CLOCK.set(now() + us);
    now()
}

pub(super) fn renew() {
    with(|radio| radio.deadline = now() + TRANSPORT_LIMIT_US);
}

// SAFETY: These clock exports implement only tests/wifi/host/vma2_kpi.hpp.
// The fixture advances virtual time only on waits and bus operations.
#[unsafe(no_mangle)]
extern "C" fn now_usec() -> u64 {
    now()
}
#[unsafe(no_mangle)]
extern "C" fn udelay(us: u32) {
    advance(us.into());
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IOSleep(ms: u32) {
    advance(ms.wrapping_mul(1000).into());
}
#[unsafe(no_mangle)]
extern "C" fn kpi_clock_get_uptime(out: &mut MaybeUninit<u64>) {
    out.write(now());
}
#[unsafe(no_mangle)]
extern "C" fn kpi_nanoseconds_to_absolutetime(ns: u64, out: &mut MaybeUninit<u64>) {
    out.write(ns / 1000);
}

// SAFETY: Dat1Interrupt::wait lends two disjoint initialized fields. The
// C++ object remains live and no interrupt worker runs during the call.
#[unsafe(no_mangle)]
extern "C" fn pectin_link_wait(armed: &mut bool, count: &mut u32, deadline: u64) -> bool {
    assert!(*armed);
    let next = with(|radio| radio.next_frame().unwrap_or(deadline).min(deadline));
    CLOCK.set(now().max(next));
    if next >= deadline {
        return false;
    }
    *armed = false;
    *count += 1;
    true
}

// SAFETY: The host replaces these non-virtual C++ methods on both LP64
// targets. The Itanium ABI passes the owning class pointer first. It is
// opaque here and all controller state lives in the thread-local fixture.
#[unsafe(export_name = "_ZN6pectin4sdio11Bcm2712Host20begin_firmware_probeEv")]
extern "C" fn begin_probe(_: *mut c_void) {
    renew();
}

pub(crate) struct Bus;

impl crate::link::Port for Bus {
    fn read(&mut self, address: u32) -> Option<u32> {
        let time = advance(20);
        with(|radio| {
            let value = radio.read32(time, address);
            (time < radio.deadline).then_some(value)
        })
    }

    fn write(&mut self, _: u32, _: u32) -> Option<()> {
        let time = advance(20);
        with(|radio| (time < radio.deadline).then_some(()))
    }

    fn now_us(&self) -> u64 {
        now()
    }
    fn sleep_ms(&mut self, ms: u32) {
        advance(ms.wrapping_mul(1000).into());
    }
    fn halted(&self, _: u32) {}
    fn ready(&self, _: u32, _: u32) {}
}

#[unsafe(export_name = "_ZN6pectin4wifi9Backplane4fifoENS_4sdio9DirectionEPhj")]
unsafe extern "C" fn fifo(_: *mut c_void, direction: u8, data: *mut u8, size: u32) -> bool {
    let time = advance(50);
    with(|radio| {
        if time >= radio.deadline {
            return false;
        }
        let size = size as usize;
        if direction == 1 {
            // SAFETY: ControlLink initializes the command or data frame and
            // all transfer padding before handing it to the synchronous FIFO.
            radio.command(time, unsafe { core::slice::from_raw_parts(data, size) });
        } else {
            // SAFETY: The live receive allocation covers the full request.
            // Initialize even the padding before creating a Rust byte slice.
            let bytes = unsafe {
                data.write_bytes(0, size);
                core::slice::from_raw_parts_mut(data, size)
            };
            radio.read(time, bytes);
        }
        true
    })
}
