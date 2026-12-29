//! C linkage for native/nvme.hpp. DMA ownership and barriers remain in the driver.
#![allow(
    unsafe_code,
    reason = "C linkage, volatile DMA accesses, callbacks and the kernel trap"
)]

mod admin;

use admin::Admin;
use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};

use crate::controller::{self, QueueAddresses, Timing};
use crate::host_memory::{self, Plan};
use crate::identify::{self, Controller, Namespace, Report, SmartHealth};
use crate::pages::{self, Pages};
use crate::queue::{self, Command, Consumed, Cursor, Outcome};
use crate::smart::{self, Request};
use crate::trim::{self, Extent, Range};

#[repr(C)]
pub struct Startup<'a> {
    context: *mut c_void,
    write: unsafe extern "C" fn(*mut c_void, u32, u32),
    timeout_ms: unsafe extern "C" fn(*mut c_void) -> u32,
    now_us: unsafe extern "C" fn(*mut c_void) -> u64,
    status: unsafe extern "C" fn(*mut c_void) -> u32,
    delay_us: unsafe extern "C" fn(*mut c_void, u32),
    prepare: unsafe extern "C" fn(*mut c_void, u32, Cursor) -> QueueAddresses,
    publish: unsafe extern "C" fn(*mut c_void),
    admin: &'a Admin,
}

#[repr(C)]
pub struct Trim {
    context: *mut c_void,
    publish: unsafe extern "C" fn(*mut c_void, *const Range, u32, &mut u64) -> bool,
    submit: unsafe extern "C" fn(*mut c_void, &Command) -> bool,
}

const _: () = {
    assert!(
        size_of::<Timing>() == 8
            && align_of::<Timing>() == 4
            && offset_of!(Timing, timeout_ms) == 4
    );
    assert!(size_of::<QueueAddresses>() == 16 && align_of::<QueueAddresses>() == 8);
    assert!(offset_of!(QueueAddresses, completion) == 8);
    assert!(size_of::<Startup>() == 72 && align_of::<Startup>() == 8);
    assert!(offset_of!(Startup, context) == 0 && offset_of!(Startup, write) == 8);
    assert!(offset_of!(Startup, timeout_ms) == 16 && offset_of!(Startup, now_us) == 24);
    assert!(offset_of!(Startup, status) == 32 && offset_of!(Startup, delay_us) == 40);
    assert!(offset_of!(Startup, prepare) == 48 && offset_of!(Startup, publish) == 56);
    assert!(offset_of!(Startup, admin) == 64);
    assert!(size_of::<Trim>() == 24 && align_of::<Trim>() == 8);
    assert!(offset_of!(Trim, context) == 0 && offset_of!(Trim, publish) == 8);
    assert!(offset_of!(Trim, submit) == 16);
    assert!(
        size_of::<Command>() == 64 && align_of::<Command>() == 64 && offset_of!(Command, word) == 0
    );
    assert!(size_of::<Extent>() == 16 && align_of::<Extent>() == 8);
    assert!(offset_of!(Extent, start) == 0 && offset_of!(Extent, blocks) == 8);
    assert!(size_of::<Range>() == 16 && align_of::<Range>() == 8);
    assert!(offset_of!(Range, attributes) == 0 && offset_of!(Range, blocks) == 4);
    assert!(offset_of!(Range, start) == 8);
    assert!(size_of::<Outcome>() == 4 && align_of::<Outcome>() == 4);
    // Native wait and slot acquisition paths supply these outcomes.
    assert!(Outcome::OutOfSync as u32 == 3 && Outcome::Timeout as u32 == 4);
    assert!(size_of::<Cursor>() == 8 && align_of::<Cursor>() == 2);
    assert!(offset_of!(Cursor, tail) == 0 && offset_of!(Cursor, head) == 2);
    assert!(offset_of!(Cursor, next) == 4 && offset_of!(Cursor, phase) == 6);
    assert!(size_of::<Consumed>() == 8 && align_of::<Consumed>() == 4);
    assert!(offset_of!(Consumed, head) == 0 && offset_of!(Consumed, wrapped) == 2);
    assert!(offset_of!(Consumed, outcome) == 4);
    assert!(size_of::<Plan>() == 40 && align_of::<Plan>() == 8);
    assert!(offset_of!(Plan, target) == 0 && offset_of!(Plan, minimum) == 8);
    assert!(offset_of!(Plan, largest) == 16 && offset_of!(Plan, smallest) == 24);
    assert!(offset_of!(Plan, entries) == 32);
    assert!(size_of::<Pages>() == 16 && align_of::<Pages>() == 8);
    assert!(
        offset_of!(Pages, first) == 0
            && offset_of!(Pages, count) == 8
            && offset_of!(Pages, valid) == 12
    );
    assert!(size_of::<Controller>() == 24 && align_of::<Controller>() == 4);
    assert!(offset_of!(Controller, rtd3e_us) == 0 && offset_of!(Controller, hmpre_pages) == 4);
    assert!(
        offset_of!(Controller, hmmin_pages) == 8 && offset_of!(Controller, hmminds_pages) == 12
    );
    assert!(offset_of!(Controller, hmmaxd) == 16 && offset_of!(Controller, supports_trim) == 18);
    assert!(
        offset_of!(Controller, supports_vwc) == 19
            && offset_of!(Controller, max_transfer_bytes) == 20
    );
    assert!(
        size_of::<Namespace>() == 16
            && align_of::<Namespace>() == 8
            && offset_of!(Namespace, sector_bytes) == 8
    );
    assert!(size_of::<SmartHealth>() == 48 && align_of::<SmartHealth>() == 8);
    assert!(offset_of!(SmartHealth, valid) == 0 && offset_of!(SmartHealth, critical_warning) == 1);
    assert!(
        offset_of!(SmartHealth, temperature_k) == 2 && offset_of!(SmartHealth, avail_spare) == 4
    );
    assert!(
        offset_of!(SmartHealth, avail_spare_thresh) == 5 && offset_of!(SmartHealth, pct_used) == 6
    );
    assert!(
        offset_of!(SmartHealth, data_units_read) == 8
            && offset_of!(SmartHealth, data_units_written) == 16
    );
    assert!(
        offset_of!(SmartHealth, power_cycles) == 24
            && offset_of!(SmartHealth, power_on_hours) == 32
    );
    assert!(offset_of!(SmartHealth, media_errors) == 40);
    assert!(size_of::<Request>() == 16 && align_of::<Request>() == 8);
    assert!(
        offset_of!(Request, destination) == 0
            && offset_of!(Request, size) == 8
            && offset_of!(Request, read) == 12
    );
};

// SAFETY: The two CAP register halves are copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_timing(low: u32, high: u32) -> Timing {
    controller::timing(low, high)
}

// SAFETY: The caller supplies a CSTS word by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_fatal(status: u32) -> bool {
    controller::fatal(status)
}

// SAFETY: The configuration word is copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_shutdown(config: u32) -> u32 {
    controller::shutdown(config)
}

// SAFETY: The status word is copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_shut_down(status: u32) -> bool {
    controller::shut_down(status)
}

// SAFETY: The native adapter supplies the RTD3E field by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_shutdown_ms(rtd3e_us: u32) -> u32 {
    controller::shutdown_ms(rtd3e_us)
}

impl controller::Startup for Startup<'_> {
    fn write(&self, offset: u32, value: u32) {
        // SAFETY: Startup writes only aligned configuration and admin queue registers.
        unsafe { (self.write)(self.context, offset, value) }
    }

    fn timeout_ms(&self) -> u32 {
        // SAFETY: Each wait reads the live controller's timeout by value.
        unsafe { (self.timeout_ms)(self.context) }
    }

    fn now_us(&self) -> u64 {
        // SAFETY: The paired native clock returns microseconds synchronously.
        unsafe { (self.now_us)(self.context) }
    }

    fn status(&self) -> u32 {
        // SAFETY: The controller's BAR stays mapped for each CSTS read.
        unsafe { (self.status)(self.context) }
    }

    fn delay_us(&self, us: u32) {
        // SAFETY: The paired delay consumes the interval by value.
        unsafe { (self.delay_us)(self.context, us) }
    }

    fn prepare(&self, id: u32, initial: Cursor) -> QueueAddresses {
        // SAFETY: Native code owns the offline pair, zeroes both rings,
        // installs the fresh cursor by value and issues the DMA barrier.
        unsafe { (self.prepare)(self.context, id, initial) }
    }

    fn publish(&self) {
        // SAFETY: The native barrier runs before enabling the controller.
        unsafe { (self.publish)(self.context) }
    }

    fn submit(&self, command: &mut Command) -> bool {
        self.admin.execute(command, |_| {}) == Outcome::Success
    }
}

/// # Safety
/// Supply a live immutable startup table with a paired context and non-throwing
/// callbacks. They must own the mapped BAR and both queue pairs and retain
/// no references after returning. The admin table must satisfy the same
/// exclusivity and DMA requirements as pectin_nvme_admin.
// SAFETY: enable_controller_and_create_ioq takes the I/O queue offline first.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_start(io: &Startup<'_>) -> bool {
    controller::start(io)
}

// SAFETY: Bus addresses are opaque words, never dereferenced by the encoder.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_identify(namespace: bool, address: u64) -> Command {
    Command::identify(namespace, address)
}

// SAFETY: The log page address is a scalar bus address.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_health(address: u64) -> Command {
    Command::health(address)
}

// SAFETY: Only scalar command fields cross the interface.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_transfer(
    write: bool,
    lba: u64,
    blocks: u32,
    first: u64,
    second: u64,
) -> Command {
    Command::transfer(write, lba, blocks, first, second)
}

// SAFETY: Returns a complete command in the checked native layout.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_flush() -> Command {
    Command::flush()
}

// SAFETY: The feature flag is copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_write_cache(enable: bool) -> Command {
    Command::write_cache(enable)
}

// SAFETY: Returns a complete command by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_write_cache_state() -> Command {
    Command::write_cache_state()
}

impl trim::Device for Trim {
    fn publish(&self, batch: &[Range]) -> Option<u64> {
        let mut physical = 0;
        // SAFETY: The native callback copies 1..=64 initialized ranges before
        // returning and borrows the disjoint output only for this call.
        let published = unsafe {
            (self.publish)(
                self.context,
                batch.as_ptr(),
                batch.len() as u32,
                &mut physical,
            )
        };
        published.then_some(physical)
    }

    fn submit(&self, command: &Command) -> bool {
        // SAFETY: The previous publish reserved this context's DMA slot.
        // Native submission consumes the command and releases the slot.
        unsafe { (self.submit)(self.context, command) }
    }
}

/// # Safety
/// Supply a live capacity reader and the synchronous callbacks described by
/// pectin_nvme_unmap. A zero capacity rejects the current chunk.
// SAFETY: blk_doDiscard owns the request context and checks the live controller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_discard(
    start: u64,
    blocks: u64,
    capacity: unsafe extern "C" fn() -> u64,
    io: &Trim,
) -> bool {
    trim::discard(
        Extent { start, blocks },
        // SAFETY: The callback reads the controller afresh for each chunk.
        || unsafe { capacity() },
        io,
    )
}

/// # Safety
/// Lend count aligned, initialized IOKit extents in a single allocation,
/// unchanged until return. Pair the live context with non-throwing callbacks
/// that copy each batch synchronously, return its physical address on success,
/// then consume the command and release the matching slot even on failure.
// SAFETY: blk_doUnmap borrows the extents and keeps the context on its stack.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_unmap(
    extents: *const Extent,
    count: u32,
    total: u64,
    io: &Trim,
) -> bool {
    if extents.is_null() || count == 0 {
        return true;
    }
    // SAFETY: The caller lends the array. Even u32::MAX extents fit in isize
    // bytes on the 64-bit target.
    let extents = unsafe { core::slice::from_raw_parts(extents, count as usize) };
    trim::unmap(extents, total, io)
}

// SAFETY: The list bus address is only encoded in the command.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_host_memory(
    flags: u32,
    pages: u32,
    list: u64,
    entries: u32,
) -> Command {
    Command::host_memory(flags, pages, list, entries)
}

// SAFETY: All sizes and limits are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_plan(
    preferred: u32,
    minimum: u32,
    descriptor_pages: u32,
    descriptors: u16,
    cap: u64,
) -> Plan {
    host_memory::plan(preferred, minimum, descriptor_pages, descriptors, cap)
}

// SAFETY: The native caller supplies two byte counts.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_usable(bytes: u64, minimum: u64) -> bool {
    host_memory::usable(bytes, minimum)
}

// SAFETY: nvme.hpp passes the checked native Outcome enum.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_lost_queue(result: Outcome) -> bool {
    queue::lost_queue(result)
}

// SAFETY: The caller supplies a command dword, a valid Outcome and a flag.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_retry(word: u32, result: Outcome, repeated: bool) -> bool {
    queue::retry(word, result, repeated)
}

// SAFETY: Returns an initialized cursor, including on first use.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_reset() -> Cursor {
    Cursor::reset()
}

/// # Safety
/// Lend a live, initialized and aligned command exclusively for this call.
// SAFETY: submit_io_slots tags a local command before storing it in the ring.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_tag(command: &mut Command, id: u16) {
    command.tag(id);
}

/// # Safety
/// Lend an initialized and aligned local command exclusively for this call.
// SAFETY: The adapter passes its private command before the DMA store.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_issue(id: u16, command: &mut Command) -> u16 {
    queue::issue(id, command)
}

// SAFETY: Only the current tail index and queue depth are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_posted(tail: u16, depth: u32) -> u16 {
    queue::posted(tail, depth)
}

// SAFETY: Native code snapshots the completion fields before returning the slot.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_complete(
    head: u16,
    depth: u32,
    status: u16,
    mismatched: bool,
) -> Consumed {
    queue::complete(head, depth, status, mismatched)
}

// SAFETY: Only scalar offset arithmetic crosses the ABI.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_doorbell(id: u16, completion: bool, stride: u32) -> u32 {
    queue::doorbell(id, completion, stride)
}

// SAFETY: The caller passes CAP's high dword by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_supports_pages(high: u32) -> bool {
    pages::supports_pages(high)
}

/// # Safety
/// Provide a page of 512 aligned, writable u64 entries. The slot must be
/// exclusively CPU-owned until publication after all appends have completed.
// SAFETY: transfer_command gives every occupied slot a separate PRP page.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_append(
    list: *mut u64,
    first: u64,
    count: u32,
    address: u64,
    length: u64,
    last: bool,
) -> Pages {
    let pages = Pages {
        first,
        count,
        valid: false,
    };
    pages.append(address, length, last, |index, value| {
        // SAFETY: append checks 1..=LIST_CAPACITY before subtracting one.
        // Write a single volatile word to the uncached mapping.
        unsafe { list.add(index as usize).write_volatile(value) }
    })
}

// SAFETY: The current page count is passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_nvme_uses_list(count: u32) -> bool {
    pages::uses_list(count)
}

/// # Safety
/// For two pages, the CPU must still own the aligned, initialized first list entry.
// SAFETY: transfer_command reads the second address before command submission.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_second(count: u32, address: u64, list: *const u64) -> u64 {
    pages::second(count, address, || {
        // SAFETY: The first entry was written by append when count reached two.
        unsafe { list.read_volatile() }
    })
}

/// # Safety
/// Lend an initialized 16-byte output buffer exclusively until return.
// SAFETY: register_nvme passes its zero-initialized local revision string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_revision(version: u32, output: &mut [u8; 16]) {
    identify::revision(version, output);
}

/// # Safety
/// Supply a completed 4096-byte DMA page and three separate initialized
/// output arrays of 21, 41 and 9 bytes. Lend the outputs exclusively without
/// overlapping the page, and prevent page reuse through the call.
// SAFETY: nvme_identify_and_smart owns the completed page and ControllerInfo.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_controller(
    bytes: *const u8,
    serial: &mut [u8; 21],
    model: &mut [u8; 41],
    firmware: &mut [u8; 9],
) -> Controller {
    Report(|offset| {
        // SAFETY: Controller fields end at byte 525. Each read is a volatile byte.
        unsafe { bytes.add(offset).read_volatile() }
    })
    .controller(serial, model, firmware)
}

/// # Safety
/// Supply a completed 4096-byte Identify Namespace page, stable until return.
// SAFETY: The caller owns the page until the next admin command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_first_namespace(bytes: *const u8) -> Namespace {
    Report(|offset| {
        // SAFETY: The format nibble bounds the last byte read to offset 190.
        unsafe { bytes.add(offset).read_volatile() }
    })
    .first_namespace()
}

/// # Safety
/// Supply a stable initialized 512-byte snapshot for this call.
// SAFETY: HealthLog snapshots the completed page under the controller lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_smart_health(bytes: *const u8) -> SmartHealth {
    Report(|offset| {
        // SAFETY: The final low counter spans offsets 160 through 167.
        unsafe { bytes.add(offset).read_volatile() }
    })
    .health()
}

/// # Safety
/// Non-null scalar and inline inputs must cover their declared counts and
/// stay readable for this call. The scalar must be aligned for u64.
// SAFETY: nvme.hpp passes the kernel's IOExternalMethodArguments buffers.
// The embedded copyout address is never interpreted as a Rust pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_decode(
    selector: u32,
    scalar_count: u32,
    scalar: *const u64,
    input_size: u32,
    input: *const u8,
    output_count: u32,
    has_output: bool,
) -> Request {
    let scalar = (!scalar.is_null()).then_some(|| {
        // SAFETY: decode requests this value only for one declared scalar.
        unsafe { scalar.read() }
    });
    let input = (!input.is_null()).then_some(Report(|offset| {
        // SAFETY: decode checks for exactly 12 or 16 bytes before reading each
        // packed field and reads NUMD only for the 16-byte request.
        unsafe { input.add(offset).read_volatile() }
    }));
    smart::decode(
        selector,
        scalar_count,
        scalar,
        input_size,
        input,
        output_count,
        has_output,
    )
}

/// # Safety
/// Lend the aligned, initialized next-sample deadline exclusively for the call.
// SAFETY: The controller lock serializes HealthLog access.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_nvme_sample_due(now: u64, next_us: &mut u64) -> bool {
    smart::sample_due(now, next_us)
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
