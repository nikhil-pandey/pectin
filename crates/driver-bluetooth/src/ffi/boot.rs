//! Borrowed UART, aligned HCD word reader, timing and diagnostics during boot.

use crate::boot::{self, Failure};
use crate::hcd::Reservation;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use pectin_kernel_io_pages::IoPages;

type Region = *const c_void;

#[repr(C)]
struct Controller {
    uart: Region,
    read: unsafe extern "C" fn(Region, u32) -> u32,
    write: unsafe extern "C" fn(Region, u32, u32),
    now: extern "C" fn() -> u64,
    delay_us: extern "C" fn(u32),
    sleep_ms: extern "C" fn(u32),
    failed: unsafe extern "C" fn(Region, Failure),
    ready: extern "C" fn(u32),
    truncated: extern "C" fn(u32, u32),
    rejected: extern "C" fn(u32, u16, u8),
    version: extern "C" fn(u32, u8, u16, u16, u16),
    address: unsafe extern "C" fn(*const u8),
}

const _: () = {
    assert!(size_of::<Reservation>() == 24 && align_of::<Reservation>() == 8);
    assert!(offset_of!(Reservation, address) == 0 && offset_of!(Reservation, size) == 4);
    assert!(offset_of!(Reservation, crc32) == 8 && offset_of!(Reservation, valid) == 12);
    assert!(offset_of!(Reservation, page_mask) == 16);
    assert!(size_of::<Failure>() == 1 && align_of::<Failure>() == 1);
    assert!(Failure::RomReset as u8 == 0 && Failure::Minidriver as u8 == 1);
    assert!(Failure::FirmwareReset as u8 == 2 && Failure::OperationalBaud as u8 == 3);
    assert!(Failure::Verification as u8 == 4);
    assert!(size_of::<Controller>() == 96 && align_of::<Controller>() == 8);
    assert!(offset_of!(Controller, uart) == 0 && offset_of!(Controller, read) == 8);
    assert!(offset_of!(Controller, write) == 16 && offset_of!(Controller, now) == 24);
    assert!(offset_of!(Controller, delay_us) == 32 && offset_of!(Controller, sleep_ms) == 40);
    assert!(offset_of!(Controller, failed) == 48 && offset_of!(Controller, ready) == 56);
    assert!(offset_of!(Controller, truncated) == 64 && offset_of!(Controller, rejected) == 72);
    assert!(offset_of!(Controller, version) == 80 && offset_of!(Controller, address) == 88);
};

impl boot::Controller for Controller {
    fn read(&self, offset: u32) -> u32 {
        // SAFETY: Only the mapped UART data and status registers are polled.
        unsafe { (self.read)(self.uart, offset) }
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: The bring-up thread owns UARTA before its IRQ is enabled.
        unsafe { (self.write)(self.uart, offset, value) }
    }

    fn now(&self) -> u64 {
        (self.now)()
    }

    fn delay_us(&self, us: u32) {
        (self.delay_us)(us)
    }

    fn sleep_ms(&self, ms: u32) {
        (self.sleep_ms)(ms)
    }

    fn failed(&self, error: Failure) {
        // SAFETY: The native ROM reset diagnostic reads the same live UART.
        unsafe { (self.failed)(self.uart, error) }
    }

    fn ready(&self, baud: u32) {
        (self.ready)(baud)
    }

    fn truncated(&self, record: u32, offset: u32) {
        (self.truncated)(record, offset)
    }

    fn rejected(&self, record: u32, opcode: u16, length: u8) {
        (self.rejected)(record, opcode, length)
    }

    fn version(&self, record_count: u32, hci: u8, revision: u16, manufacturer: u16, lmp: u16) {
        (self.version)(record_count, hci, revision, manufacturer, lmp)
    }

    fn address(&self, bytes: &[u8; 6]) {
        // SAFETY: The native logger reads the six bytes synchronously.
        unsafe { (self.address)(bytes.as_ptr()) }
    }
}

/// # Safety
/// Supply the fixed boot reservation, the platform page mask and an exclusive
/// native region on the bring-up thread. A successful mapping must cover all
/// aligned words through the final byte. The synchronous callbacks must not
/// retain the page descriptor or unwind. Lend a separate writable CRC slot.
// SAFETY: map_hcd releases OSData before mapping and retains the region for upload.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_map_hcd(
    image: Reservation,
    region: *mut c_void,
    map: unsafe extern "C" fn(*mut c_void, &IoPages, usize) -> bool,
    read: unsafe extern "C" fn(Region, u32) -> u32,
    crc: &mut MaybeUninit<u32>,
) -> bool {
    let verified = image.verify(
        // SAFETY: The native owner exclusively lends the region during setup.
        |pages, bytes| unsafe { map(region, pages, bytes) },
        // SAFETY: Only called after mapping. The shared reader requests
        // aligned words within the page-rounded device reservation.
        |offset| unsafe { read(region, offset) },
    );
    let Some(observed) = verified else {
        return false;
    };
    crc.write(observed);
    true
}

/// # Safety
/// Keep the controller, mapped UART and verified HCD mapping live for the
/// whole call. The latter covers size bytes rounded up to the next word.
/// Run exclusively on the bring-up thread before enabling interrupts.
// SAFETY: The caller owns both mappings and supplies synchronous operations.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_upload(io: &Controller, hcd: Region, size: u32) -> bool {
    boot::upload(
        io,
        |offset| {
            // SAFETY: Each header and payload fits the remaining image.
            // The shared radio reader aligns offsets down to whole words.
            unsafe { (io.read)(hcd, offset) }
        },
        size,
    )
}

/// # Safety
/// Retain the UART and controller as for upload. Lend the six initialized
/// MAC bytes immutably after both native address sources finish.
// SAFETY: Native code retains the address on the bring-up thread's stack.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_finish(io: &Controller, mac: &[u8; 6], found: bool) -> bool {
    boot::finish(io, *mac, found)
}
