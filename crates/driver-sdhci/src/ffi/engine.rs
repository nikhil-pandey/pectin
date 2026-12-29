//! Register and DMA operations from native/engine.hpp. The controller owns
//! the transfer buffers even while Rust fills the idle descriptor table.
use crate::command::Register;
use crate::engine::{Port, Request};
use crate::transfer::{self, Descriptor, Segment};
use core::ffi::c_void;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::slice;

// Native I/O borrows this immutable request only during a callback.
// Its raw buffer mappings can be reused by a nested verification.
#[repr(C)]
pub struct Buffer {
    pub(super) lba: u64,
    pub(super) count: u32,
    pub(super) read: bool,
    pub(super) buffer: *mut u8,
    pub(super) segments: *const Segment,
    pub(super) segment_count: u32,
    pub(super) cache: *mut c_void,
}

#[repr(C)]
struct Scatter {
    table: *mut MaybeUninit<Descriptor>,
    segments: *const Segment,
    capacity: u32,
    count: u32,
}

#[repr(C)]
pub struct EngineOps {
    wait: unsafe extern "C" fn(u32, u32) -> bool,
    read: unsafe extern "C" fn(u32) -> u32,
    write: unsafe extern "C" fn(u32, u32),
    poll: unsafe extern "C" fn(u32, u64, u32) -> u32,
    deadline: unsafe extern "C" fn(u64) -> u64,
    expired: unsafe extern "C" fn(u64) -> bool,
    pause: unsafe extern "C" fn(bool),
    block: unsafe extern "C" fn(&Buffer, u32),
    scatter: unsafe extern "C" fn(&Buffer) -> Scatter,
    clean_table: unsafe extern "C" fn(u32),
    clean_data: unsafe extern "C" fn(&Buffer, u32),
    error: unsafe extern "C" fn(&Buffer, u32, u32, u32),
    timeout: unsafe extern "C" fn(&Buffer, u32),
}

const _: () = {
    assert!(size_of::<Buffer>() == 48 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, lba) == 0 && offset_of!(Buffer, count) == 8);
    assert!(offset_of!(Buffer, read) == 12 && offset_of!(Buffer, buffer) == 16);
    assert!(offset_of!(Buffer, segments) == 24 && offset_of!(Buffer, segment_count) == 32);
    assert!(offset_of!(Buffer, cache) == 40);
    assert!(size_of::<Request>() == 32 && align_of::<Request>() == 8);
    assert!(offset_of!(Request, lba) == 0 && offset_of!(Request, descriptor_address) == 8);
    assert!(offset_of!(Request, blocks) == 16 && offset_of!(Request, capacity) == 20);
    assert!(offset_of!(Request, read) == 24 && offset_of!(Request, high_capacity) == 25);
    assert!(offset_of!(Request, auto_count) == 26 && offset_of!(Request, dma) == 27);
    assert!(size_of::<Scatter>() == 24 && align_of::<Scatter>() == 8);
    assert!(offset_of!(Scatter, table) == 0 && offset_of!(Scatter, segments) == 8);
    assert!(offset_of!(Scatter, capacity) == 16 && offset_of!(Scatter, count) == 20);
    assert!(size_of::<EngineOps>() == 104 && align_of::<EngineOps>() == 8);
    assert!(offset_of!(EngineOps, wait) == 0 && offset_of!(EngineOps, read) == 8);
    assert!(offset_of!(EngineOps, write) == 16 && offset_of!(EngineOps, poll) == 24);
    assert!(offset_of!(EngineOps, deadline) == 32 && offset_of!(EngineOps, expired) == 40);
    assert!(offset_of!(EngineOps, pause) == 48 && offset_of!(EngineOps, block) == 56);
    assert!(offset_of!(EngineOps, scatter) == 64 && offset_of!(EngineOps, clean_table) == 72);
    assert!(offset_of!(EngineOps, clean_data) == 80 && offset_of!(EngineOps, error) == 88);
    assert!(offset_of!(EngineOps, timeout) == 96);
};

pub(super) struct Device<'a> {
    pub(super) ops: &'a EngineOps,
    pub(super) context: &'a Buffer,
}

impl Port for Device<'_> {
    fn wait(&self, mask: u32, ms: u32) -> bool {
        // SAFETY: The controller remains locked through the inhibit wait.
        unsafe { (self.ops.wait)(mask, ms) }
    }

    fn read(&self, register: Register) -> u32 {
        // SAFETY: Only 32-bit offsets in the live mapping are selected.
        unsafe { (self.ops.read)(register as u32) }
    }

    fn write(&self, register: Register, value: u32) {
        // SAFETY: The native owner writes the selected 32-bit register.
        unsafe { (self.ops.write)(register as u32, value) }
    }

    fn poll(&self, event: u32, us: u64, spins: u32) -> u32 {
        // SAFETY: The interrupt backend retains its own wait state.
        unsafe { (self.ops.poll)(event, us, spins) }
    }

    fn deadline(&self, us: u64) -> u64 {
        // SAFETY: The platform converts microseconds to a timer tick by value.
        unsafe { (self.ops.deadline)(us) }
    }

    fn expired(&self, end: u64) -> bool {
        // SAFETY: The saved tick belongs to the same live timer.
        unsafe { (self.ops.expired)(end) }
    }

    fn pause(&self, spin: bool) {
        // SAFETY: The platform performs the requested yield or bounded delay.
        unsafe { (self.ops.pause)(spin) }
    }

    fn block(&self, index: u32) {
        // SAFETY: The caller supplied one 512-byte block per requested index.
        // C++ retains the buffer through the data-port barrier.
        unsafe { (self.ops.block)(self.context, index) }
    }

    fn describe(&self, bytes: u32) -> u32 {
        // SAFETY: ADMA is enabled and the controller passed the inhibit wait.
        let scatter = unsafe { (self.ops.scatter)(self.context) };
        if bytes == 0 || scatter.capacity == 0 || scatter.count == 0 {
            return 0;
        }
        // SAFETY: The locked controller lends its idle, aligned descriptor
        // table exclusively until the last write. No callbacks run while
        // either array is borrowed. Both u32 lengths fit a 64-bit slice.
        let table = unsafe { slice::from_raw_parts_mut(scatter.table, scatter.capacity as usize) };
        // SAFETY: The initialized segment prefix is disjoint from the table.
        let segments = unsafe { slice::from_raw_parts(scatter.segments, scatter.count as usize) };
        let mut slots = table.iter_mut();
        transfer::describe(segments, bytes, |descriptor| {
            let Some(slot) = slots.next() else {
                return false;
            };
            slot.write(descriptor);
            true
        })
    }

    fn clean_table(&self, count: u32) {
        // SAFETY: The complete emitted prefix is initialized and unborrowed.
        unsafe { (self.ops.clean_table)(count) }
    }

    fn clean_data(&self, bytes: u32) {
        // SAFETY: The native owner retains the optional mapping and length.
        unsafe { (self.ops.clean_data)(self.context, bytes) }
    }

    fn error(&self, status: u32, dma: u32, command: u32) {
        // SAFETY: The native diagnostic reads only the live request's fields.
        unsafe { (self.ops.error)(self.context, status, dma, command) }
    }

    fn timeout(&self, status: u32) {
        // SAFETY: The native diagnostic receives the final interrupt value.
        unsafe { (self.ops.timeout)(self.context, status) }
    }
}

/// # Safety
/// Keep the controller locked, mapping and request live and callbacks
/// synchronous. Supply the initialized segments and a separate aligned,
/// writable descriptor table. Exclude all DMA during table construction
/// and retain mapping ownership until the controller releases it.
// SAFETY: The direct scatter caller retains its borrowed mapping and segments.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_adma(
    ops: &EngineOps,
    context: &Buffer,
    request: Request,
) -> bool {
    request.adma(&Device { ops, context })
}
