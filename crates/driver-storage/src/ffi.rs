//! Synchronous borrows for native/storage.hpp and native/boot.hpp.
#![allow(
    unsafe_code,
    reason = "Native callbacks, borrowed disk and firmware bytes, C linkage and kernel trap"
)]

use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::{ptr, slice};

use crate::block::{self, Chunk, Measurement, Progress, Query};
use crate::boot;
use crate::firmware::target::{Target, TargetList};
use crate::firmware::{Firmware, HdmiAudioNode};
use crate::gpt::{self, Partitions, Table};

const _: () = {
    assert!(Query::Capacity as u8 == 0 && Query::Sector as u8 == 1 && Query::LastBlock as u8 == 2);
    assert!(size_of::<Chunk>() == 32 && align_of::<Chunk>() == 8);
    assert!(offset_of!(Chunk, lba) == 0 && offset_of!(Chunk, offset) == 8);
    assert!(offset_of!(Chunk, blocks) == 16 && offset_of!(Chunk, bytes) == 24);
    assert!(size_of::<Progress>() == 16 && align_of::<Progress>() == 8);
    assert!(offset_of!(Progress, bytes) == 0 && offset_of!(Progress, complete) == 8);
    assert!(size_of::<Measurement>() == 16 && align_of::<Measurement>() == 8);
    assert!(offset_of!(Measurement, value) == 0 && offset_of!(Measurement, valid) == 8);
    assert!(size_of::<Table>() == 16 && align_of::<Table>() == 8);
    assert!(
        offset_of!(Table, start) == 0
            && offset_of!(Table, count) == 8
            && offset_of!(Table, width) == 12
    );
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

/// # Safety
/// Pair a live native context with a non-throwing transfer callback. Keep its
/// controller and request buffers valid for every chunk until return.
// SAFETY: storage.hpp keeps the controller's transfer closure on the stack.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_issue(
    first: u64,
    count: u64,
    sector: u32,
    maximum: u32,
    context: *mut c_void,
    transfer: unsafe extern "C" fn(*mut c_void, Chunk) -> bool,
) -> Progress {
    block::issue(first, count, sector, maximum, |chunk| {
        // SAFETY: The live context is passed back only to its synchronous transfer.
        unsafe { transfer(context, chunk) }
    })
}

/// # Safety
/// Supply non-throwing callbacks for the same live native chunk, request and device.
// SAFETY: storage.hpp retains the chunk and both closures for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_buffered(
    write: bool,
    context: *mut c_void,
    copy: unsafe extern "C" fn(*mut c_void) -> bool,
    device: unsafe extern "C" fn(*mut c_void) -> bool,
) -> bool {
    block::buffered(
        write,
        // SAFETY: The request buffer is lent to this synchronous copy.
        || unsafe { copy(context) },
        // SAFETY: The same native context holds the device and its chunk.
        || unsafe { device(context) },
    )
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
/// Lend at least the first 88 initialized bytes of a GPT header immutably.
// SAFETY: Table::parse receives a completed sector read, without alignment requirements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_table(header: &[u8; 88]) -> Table {
    gpt::table(header).unwrap_or_default()
}

/// # Safety
/// For three or more sectors, lend all sectors in one immutable allocation.
/// Supply a live, non-throwing matcher reading only the current entry until return.
// SAFETY: storage.hpp lends a completed disk snapshot and stack-local matcher.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_prefix(
    data: *const u8,
    sectors: u32,
    context: *mut c_void,
    root: unsafe extern "C" fn(*mut c_void, *const u8) -> bool,
) -> Partitions {
    if sectors < 3 {
        return Partitions::default();
    }
    // SAFETY: Each supplied sector contains 512 initialized bytes. The u32
    // count times 512 fits isize on the 64-bit driver and host.
    let disk = unsafe { slice::from_raw_parts(data, sectors as usize * 512) };
    gpt::prefix(disk, |entry| {
        // SAFETY: The callback receives a complete entry of at least 128 bytes.
        unsafe { root(context, entry.as_ptr()) }
    })
}

/// # Safety
/// Lend the type and partition GUID bytes and recorded GPT UUID immutably.
// SAFETY: boot_device.cpp supplies a complete GPT entry and the 16-byte record.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_root_entry(entry: &[u8; 32], uuid: &[u8; 16]) -> bool {
    gpt::root_entry(entry, uuid)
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
