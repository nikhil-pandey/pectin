//! Synchronous borrows for native/storage.hpp and native/boot.hpp.
#![allow(
    unsafe_code,
    reason = "Native callbacks, borrowed disk and firmware bytes, C linkage and kernel trap"
)]

mod card;

use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::{ptr, slice};

use crate::boot;
use crate::firmware::target::{Target, TargetList};
use crate::firmware::{Firmware, HdmiAudioNode};
use pectin_driver_block::block::{self, Chunk, Measurement, Path, Progress, Query, Segment};
use pectin_driver_block::gpt::{Partitions, card::Repair};

const _: () = {
    assert!(Query::Capacity as u8 == 0 && Query::Sector as u8 == 1 && Query::LastBlock as u8 == 2);
    assert!(size_of::<Chunk>() == 32 && align_of::<Chunk>() == 8);
    assert!(offset_of!(Chunk, lba) == 0 && offset_of!(Chunk, offset) == 8);
    assert!(offset_of!(Chunk, blocks) == 16 && offset_of!(Chunk, bytes) == 24);
    assert!(size_of::<Progress>() == 16 && align_of::<Progress>() == 8);
    assert!(offset_of!(Progress, bytes) == 0 && offset_of!(Progress, complete) == 8);
    assert!(size_of::<Measurement>() == 16 && align_of::<Measurement>() == 8);
    assert!(offset_of!(Measurement, value) == 0 && offset_of!(Measurement, valid) == 8);
    assert!(size_of::<Repair>() == 4 && align_of::<Repair>() == 4);
    assert!(Repair::None as u32 == 0 && Repair::Refused as u32 == 1);
    assert!(Repair::Failed as u32 == 2 && Repair::Written as u32 == 3);
    assert!(size_of::<Partitions>() == 2 && align_of::<Partitions>() == 1);
    assert!(offset_of!(Partitions, has_apfs) == 0 && offset_of!(Partitions, has_root) == 1);
    assert!(size_of::<HdmiAudioNode>() == 28 && align_of::<HdmiAudioNode>() == 4);
    assert!(
        offset_of!(HdmiAudioNode, compatible) == 0 && offset_of!(HdmiAudioNode, dma_parent) == 20
    );
    assert!(offset_of!(HdmiAudioNode, dma_request) == 24);
    assert!(size_of::<Firmware>() == 184 && align_of::<Firmware>() == 4);
    assert!(offset_of!(Firmware, boot_mode) == 0 && offset_of!(Firmware, partition) == 4);
    assert!(offset_of!(Firmware, rsts) == 8 && offset_of!(Firmware, power_reset) == 12);
    assert!(offset_of!(Firmware, usb_version) == 16 && offset_of!(Firmware, usb_port) == 20);
    assert!(offset_of!(Firmware, usb_route) == 24 && offset_of!(Firmware, usb_lun) == 28);
    assert!(offset_of!(Firmware, hdmi) == 32 && offset_of!(Firmware, dma40_phandle) == 88);
    assert!(
        offset_of!(Firmware, dma40_cells) == 92 && offset_of!(Firmware, dma40_channel_mask) == 96
    );
    assert!(offset_of!(Firmware, canonical) == 100 && offset_of!(Firmware, gpt) == 116);
    assert!(offset_of!(Firmware, text) == 132 && offset_of!(Firmware, eth_mac) == 169);
    assert!(
        offset_of!(Firmware, have_boot_mode) == 175 && offset_of!(Firmware, have_partition) == 176
    );
    assert!(
        offset_of!(Firmware, have_rsts) == 177 && offset_of!(Firmware, have_power_reset) == 178
    );
    assert!(offset_of!(Firmware, have_usb) == 179 && offset_of!(Firmware, recorded) == 180);
    assert!(
        offset_of!(Firmware, record_malformed) == 181
            && offset_of!(Firmware, dma40_compatible) == 182
    );
    assert!(offset_of!(Firmware, have_eth_mac) == 183);
    assert!(size_of::<Target>() == 80 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, next) == 0 && offset_of!(Target, compatible) == 8);
    assert!(offset_of!(Target, hz) == 72 && offset_of!(Target, address) == 76);
    assert!(offset_of!(Target, mode) == 77 && offset_of!(Target, spi) == 78);
};

#[repr(C)]
pub struct Scatter {
    context: *mut c_void,
    path: unsafe extern "C" fn(*mut c_void) -> Path,
    segment: unsafe extern "C" fn(*mut c_void, u64, &mut u64) -> u64,
    submit: unsafe extern "C" fn(*mut c_void, Chunk, *const Segment, u32) -> bool,
}

#[repr(C)]
pub struct Request<'a> {
    context: *mut c_void,
    transfer: unsafe extern "C" fn(*mut c_void, Chunk) -> bool,
    copy: Option<unsafe extern "C" fn(*mut c_void, u64, u64) -> bool>,
    scatter: Option<&'a Scatter>,
}

const _: () = {
    assert!(Path::Offline as u8 == 0 && Path::Buffered as u8 == 1 && Path::Direct as u8 == 2);
    assert!(size_of::<Segment>() == 16 && align_of::<Segment>() == 8);
    assert!(offset_of!(Segment, address) == 0 && offset_of!(Segment, bytes) == 8);
    assert!(size_of::<Scatter>() == 32 && align_of::<Scatter>() == 8);
    assert!(offset_of!(Scatter, context) == 0 && offset_of!(Scatter, path) == 8);
    assert!(offset_of!(Scatter, segment) == 16 && offset_of!(Scatter, submit) == 24);
    assert!(size_of::<Request>() == 32 && align_of::<Request>() == 8);
    assert!(offset_of!(Request, context) == 0 && offset_of!(Request, transfer) == 8);
    assert!(offset_of!(Request, copy) == 16 && offset_of!(Request, scatter) == 24);
};

impl block::Scatter for Scatter {
    fn path(&self) -> Path {
        // SAFETY: SD retains the locked controller and mapped request for this call.
        unsafe { (self.path)(self.context) }
    }

    fn segment(&self, offset: u64) -> (u64, u64) {
        let mut length = 0;
        // SAFETY: The descriptor is live and only this callback borrows length.
        let address = unsafe { (self.segment)(self.context, offset, &mut length) };
        (address, length)
    }

    fn submit(&self, chunk: Chunk, segments: &[Segment]) -> bool {
        // SAFETY: SD consumes the initialized prefix of at most 128 segments
        // synchronously and retains no pointers to the stack array.
        unsafe {
            (self.submit)(
                self.context,
                chunk,
                segments.as_ptr(),
                segments.len() as u32,
            )
        }
    }
}

/// # Safety
/// Keep the callback records immutable and their contexts, controller and
/// buffers live through the last synchronous call. Callbacks must not throw.
/// SD returns a valid Path and borrows each segment array only during submit.
// SAFETY: storage.hpp pairs the callbacks with the caller's stack contexts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_issue(
    first: u64,
    count: u64,
    sector: u32,
    maximum: u32,
    write: bool,
    request: &Request<'_>,
) -> Progress {
    block::issue(first, count, sector, maximum, |chunk| {
        let transfer = request.transfer;
        // SAFETY: The live context is passed back only to its synchronous transfer.
        let device = |chunk| unsafe { transfer(request.context, chunk) };
        let Some(copy) = request.copy else {
            return device(chunk);
        };
        block::transfer(
            chunk,
            write,
            request.scatter,
            // SAFETY: The caller lends the controller's bounce buffer for the copy.
            |offset, bytes| unsafe { copy(request.context, offset, bytes) },
            device,
        )
    })
}

// SAFETY: Only scalar request fields cross the interface.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_storage_direct(address: u64, write: bool) -> bool {
    block::direct(address, write)
}

// SAFETY: media.hpp passes a valid Query discriminant and initialized disk dimensions.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_storage_geometry(
    blocks: u64,
    sector: u32,
    attached: bool,
    query: Query,
) -> Measurement {
    block::geometry(blocks, sector, attached, query)
}

// SAFETY: apple_block_raw.cpp passes both byte counts by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_storage_raw_blocks(size: u64, block_size: u64) -> u64 {
    block::raw_blocks(size, block_size)
}

// SAFETY: The native disk and transfer extents are copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_storage_raw_range(lba: u64, count: u32, total: u64) -> bool {
    block::raw_range(lba, count, total)
}

/// # Safety
/// Lend a UUID and a separate, initialized and writable 37-byte output for this call.
// SAFETY: All boot_device.cpp callers provide fixed-size arrays.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_format_uuid(uuid: &[u8; 16], text: &mut [u8; 37]) {
    boot::format_uuid(uuid, text);
}

// SAFETY: The native boot mode and disk state are copied by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_storage_publish_sd(
    mode: u32,
    recorded: bool,
    has_apfs: bool,
    holds_root: bool,
) -> bool {
    boot::publish_sd(mode, recorded, has_apfs, holds_root)
}

/// # Safety
/// Lend an initialized immutable tree, an exclusive zeroed Firmware and an
/// exclusive null list head. Neither callback may throw or access these outputs.
/// The parser writes at most 16 bytes and retains no pointers. The allocator
/// returns null or a fresh, aligned Target slot exclusively lent until return.
/// The caller owns all linked nodes on both success and failure.
// SAFETY: boot_device.cpp owns the tree, startup state and native list.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_firmware<'list>(
    bytes: *const u8,
    size: u32,
    out: &mut Firmware,
    parse: unsafe extern "C" fn(*const c_char, *mut u8) -> i32,
    targets: &mut TargetList<'list>,
    allocate: unsafe extern "C" fn() -> Option<&'list mut MaybeUninit<Target<'list>>>,
) -> *const c_char {
    // SAFETY: The initialized copy remains live until after the walk.
    let tree = unsafe { slice::from_raw_parts(bytes, size as usize) };
    let result = out.collect(
        tree,
        // SAFETY: Each parser input is NUL-terminated and the output holds 16 bytes.
        |input, uuid| unsafe { parse(input.as_ptr().cast(), uuid.as_mut_ptr()) == 0 },
        targets,
        // SAFETY: The native allocator reserves a separate node on each success.
        || unsafe { allocate() },
    );
    result.err().map_or(ptr::null(), |message| message.as_ptr())
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without touching memory and trap
    // again if resumed. The driver build rejects reachable panic paths.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
