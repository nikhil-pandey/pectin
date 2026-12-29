//! Native boundaries for the SDHCI driver. No card or buffer is retained.
#![allow(
    unsafe_code,
    reason = "C linkage, borrowed card buffers and the kernel panic trap"
)]

mod bus;
mod command;

use core::ffi::c_char;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::slice;

use crate::card_layout::{self, Snapshot};
use crate::identity::{self, Cid};
use crate::transfer::{self, Descriptor, Segment, Transfer};

const _: () = {
    assert!(size_of::<Descriptor>() == 12 && align_of::<Descriptor>() == 4);
    assert!(offset_of!(Descriptor, control) == 0 && offset_of!(Descriptor, low) == 4);
    assert!(offset_of!(Descriptor, high) == 8);
    assert!(size_of::<Segment>() == 16 && align_of::<Segment>() == 8);
    assert!(offset_of!(Segment, address) == 0 && offset_of!(Segment, bytes) == 8);
    assert!(size_of::<Transfer>() == 16 && align_of::<Transfer>() == 4);
    assert!(offset_of!(Transfer, size_count) == 0 && offset_of!(Transfer, argument) == 4);
    assert!(offset_of!(Transfer, auto_count) == 8 && offset_of!(Transfer, command) == 12);
    assert!(size_of::<Cid>() == 28 && align_of::<Cid>() == 4);
    assert!(offset_of!(Cid, serial) == 0 && offset_of!(Cid, application) == 4);
    assert!(offset_of!(Cid, manufacturer) == 6 && offset_of!(Cid, name) == 7);
    assert!(offset_of!(Cid, revision) == 13 && offset_of!(Cid, date) == 17);
};

/// # Safety
/// Lend count initialized segments and capacity writable, possibly uninitialized
/// descriptors in separate, aligned contiguous allocations. Exclude other access
/// to the table including DMA until return. The controller must be idle, and
/// C++ must clean the emitted range before issuing the next transfer.
// SAFETY: transfer_adma2_once waits for inhibit, lends the prepared table,
// then performs cache maintenance and programs the controller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_describe(
    table: *mut MaybeUninit<Descriptor>,
    capacity: u32,
    segments: *const Segment,
    count: u32,
    bytes: u32,
) -> u32 {
    if bytes == 0 || capacity == 0 || count == 0 {
        return 0;
    }
    // SAFETY: The caller provides the two disjoint arrays above. Both u32
    // counts fit even after multiplying by the element size on 64-bit targets.
    let table = unsafe { slice::from_raw_parts_mut(table, capacity as usize) };
    // SAFETY: The segment list is initialized, stable and aligned for the call.
    let segments = unsafe { slice::from_raw_parts(segments, count as usize) };
    transfer::describe(table, segments, bytes)
}

// SAFETY: native/transfer.hpp passes scalar geometry and uses the checked register layout.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_transfer(
    lba: u64,
    blocks: u32,
    read: bool,
    high_capacity: bool,
    path: u32,
) -> Transfer {
    transfer::transfer(lba, blocks, read, high_capacity, path)
}

// SAFETY: The native reader passes the high CSD response word by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_version(word3: u32) -> u32 {
    transfer::version(word3)
}

// SAFETY: Only the three CSD words containing capacity fields are needed.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_capacity(word1: u32, word2: u32, word3: u32) -> u64 {
    transfer::capacity(word1, word2, word3)
}

// SAFETY: Both native frequencies and the returned control word are scalars.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_internal_clock(source: u32, target: u32) -> u32 {
    transfer::internal_clock(source, target)
}

/// # Safety
/// For nonzero length lend one contiguous immutable allocation of that many
/// initialized bytes for this call.
// SAFETY: native/card_layout.hpp supplies the complete checksum input.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_checksum(data: *const u8, bytes: u32) -> u32 {
    if bytes == 0 {
        return 0;
    }
    // SAFETY: The byte slice needs no alignment, and u32 fits isize on ARM64.
    card_layout::checksum(unsafe { slice::from_raw_parts(data, bytes as usize) })
}

/// # Safety
/// Lend the first two initialized sectors immutably after the prefix read.
// SAFETY: native/card_layout.hpp calls this only after a complete read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_backup(front: &[u8; 1024], blocks: u64) -> bool {
    card_layout::backup(front, blocks)
}

/// # Safety
/// Lend the 34-sector prefix and 33-sector backup in one initialized, exclusively
/// owned buffer. Both reads and cache maintenance must be complete, and no DMA
/// or other access may overlap this call.
// SAFETY: native/card_layout.hpp waits for both transfers before lending the buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_reconstruct(
    snapshot: &mut Snapshot,
    blocks: u64,
    start: u64,
    count: u32,
    width: u32,
) -> bool {
    card_layout::reconstruct(snapshot, blocks, start, count, width)
}

// SAFETY: The native identity adapter receives only pointers to static C strings.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_spec_version(scr0: u8, scr2: u8, scr3: u8) -> *const c_char {
    identity::spec_version(scr0, scr2, scr3).as_ptr()
}

// SAFETY: The card class string has static lifetime. Inputs are scalars.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_sdhci_card_type(capacity: u64, sdhc: bool) -> *const c_char {
    identity::card_type(capacity, sdhc).as_ptr()
}

/// # Safety
/// Lend a zeroed, aligned, exclusively writable Cid for this call.
// SAFETY: native/identity.hpp lends a private local and copies register values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_cid(out: &mut Cid, w0: u32, w1: u32, w2: u32, w3: u32) {
    identity::cid(out, w0, w1, w2, w3);
}

/// # Safety
/// Supply exclusive access to an initialized 11-byte serial string buffer.
// SAFETY: publish_block_device lends a zeroed local array for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_serial(out: &mut [u8; 11], number: u32) {
    identity::serial(out, number);
}

/// # Safety
/// Supply 48 exclusive initialized output bytes and a separate immutable mode
/// string of at least length bytes. The native adapter limits length to 47.
// SAFETY: The block instance is still private and the mode name has static lifetime.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_transport(
    out: &mut [u8; 48],
    mode: *const u8,
    length: u32,
    mhz: u32,
    adma: bool,
) {
    if mode.is_null() {
        return;
    }
    // SAFETY: Native code counted these bytes up to the NUL or output capacity.
    let mode = unsafe { slice::from_raw_parts(mode, length.min(47) as usize) };
    identity::transport(out, mode, mhz, adma);
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: XNU cannot unwind. Trap without touching memory and trap again
    // if resumed. The driver object check rejects any reachable panic path.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
