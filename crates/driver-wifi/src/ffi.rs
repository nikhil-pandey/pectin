//! Synchronous C linkage for firmware and control adapters.
//! No Rust reference outlives a call or spans native ownership of a DMA buffer.
#![allow(
    unsafe_code,
    reason = "C linkage, borrowed buffers and the kernel trap"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::slice;
#[cfg(any(test, target_os = "none"))]
use pectin_platform_firmware::FDT_MAX;

use crate::control::{self, Glom, Header};
use crate::firmware::{self, Descriptor};
use crate::station_ffi::ByteView;

const _: () = {
    assert!(size_of::<Descriptor>() == 20 && align_of::<Descriptor>() == 4);
    assert!(offset_of!(Descriptor, bytes) == 0 && offset_of!(Descriptor, binary_bytes) == 4);
    assert!(offset_of!(Descriptor, nvram_bytes) == 8 && offset_of!(Descriptor, clm_bytes) == 12);
    assert!(offset_of!(Descriptor, crc32) == 16);
    assert!(size_of::<Header>() == 8 && align_of::<Header>() == 2);
    assert!(offset_of!(Header, size) == 0 && offset_of!(Header, channel) == 2);
    assert!(offset_of!(Header, offset) == 3 && offset_of!(Header, credit) == 4);
    assert!(offset_of!(Header, flow) == 5 && offset_of!(Header, descriptor) == 6);
    assert!(size_of::<Glom>() == 136 && align_of::<Glom>() == 4);
    assert!(offset_of!(Glom, segments) == 0 && offset_of!(Glom, count) == 128);
    assert!(offset_of!(Glom, bytes) == 132);
};

fn publish<T>(out: &mut MaybeUninit<T>, value: Option<T>) -> bool {
    if let Some(value) = value {
        out.write(value);
        true
    } else {
        false
    }
}

#[cfg(any(test, target_os = "none"))]
#[inline(always)]
pub(super) fn decode_descriptor(data: Option<&[u8]>, out: &mut MaybeUninit<Descriptor>) -> bool {
    let descriptor = data.and_then(|bytes| firmware::descriptor(bytes.try_into().ok()?));
    publish(out, descriptor)
}

/// # Safety
/// A non-null view must name one initialized, immutable firmware copy.
#[cfg(any(test, target_os = "none"))]
pub(crate) unsafe fn copied_board_mac(copy: ByteView) -> Option<[u8; 6]> {
    if copy.count > FDT_MAX {
        return None;
    }
    // SAFETY: The caller lends the copy for this call. ByteView rejects null
    // for a nonempty tree without dereferencing the pointer.
    firmware::board_mac(unsafe { copy.as_slice() }?)
}

/// # Safety
/// Supply separate input and output ranges, each in one allocation, and a
/// six-byte address. Lend input and address read-only and output exclusively.
// SAFETY: upload reserves adjacent non-overlapping 4096-byte scratch areas.
// The packed output can be uninitialized on entry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_nvram(
    out: *mut MaybeUninit<u8>,
    capacity: u32,
    input: *const u8,
    length: u32,
    mac: &[u8; 6],
) -> u32 {
    if out.is_null()
        || capacity as usize > firmware::NVRAM_MAX
        || length as usize > firmware::NVRAM_MAX
    {
        return 0;
    }
    // SAFETY: The caller supplies the exclusive output allocation, alignment one.
    let target = unsafe { slice::from_raw_parts_mut(out, capacity as usize) };
    let input = ByteView::new(input, length as usize);
    // SAFETY: A complete read initialized the input prefix.
    let source = unsafe { input.as_slice() };
    source
        .and_then(|source| firmware::nvram(target, source, mac))
        .unwrap_or(0)
}

// SAFETY: Native control code passes only byte counts by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_remaining(bytes: u32, capacity: u32) -> u32 {
    control::remaining(bytes, capacity)
}

// SAFETY: Native control code passes sequence and reported credit by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_credit(sequence: u8, reported: u8) -> u8 {
    control::credit(sequence, reported)
}

/// # Safety
/// Lend twelve exclusively writable bytes for the SDPCM header.
// SAFETY: native/control.hpp supplies the start of the transmit frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_pack_header(
    out: &mut MaybeUninit<[u8; 12]>,
    size: u16,
    sequence: u8,
) {
    control::pack_header(out.write([0; 12]), size, sequence)
}

/// # Safety
/// Lend a complete twelve-byte header and a disjoint aligned writable result.
// SAFETY: native/control.hpp checks the available length before borrowing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_header(
    data: &[u8; 12],
    limit: u32,
    out: &mut MaybeUninit<Header>,
) -> bool {
    publish(out, control::header(data, limit))
}

/// # Safety
/// Lend the descriptor range in one allocation read-only and a separate
/// aligned, initialized Glom exclusively for this call.
// SAFETY: receive_glom supplies a zero-initialized local aggregate.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_glom_descriptor(
    data: *const u8,
    count: u32,
    glom: &mut Glom,
) -> bool {
    let packet = ByteView::new(data, if count > 128 { 0 } else { count as usize });
    // SAFETY: The native caller lends the descriptor from the current packet.
    let descriptor = unsafe { packet.as_slice() };
    glom.parse(descriptor.unwrap_or_default())
}

/// # Safety
/// Lend the initialized aggregate and the first glom.bytes bytes of the FIFO
/// read immutably and an aligned, disjoint, exclusively writable header.
// SAFETY: receive_glom waits for the read to complete before validation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_validate_glom(
    buffer: *const u8,
    glom: &Glom,
    out: &mut MaybeUninit<Header>,
) -> bool {
    if glom.count == 0 || glom.bytes > control::GLOM_LIMIT {
        return false;
    }
    let packet = ByteView::new(buffer, glom.bytes as usize);
    // SAFETY: glom.bytes is the unpadded length of the completed read.
    let Some(buffer) = (unsafe { packet.as_slice() }) else {
        return false;
    };
    let Some(outer) = control::header(buffer, control::GLOM_LIMIT) else {
        return false;
    };
    out.write(outer);
    glom.validate(buffer, outer)
}

/// # Safety
/// Lend one complete twelve-byte header read-only and a separate aligned,
/// exclusively writable header result.
// SAFETY: The native adapter checks segment length and passes its first byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_subframe(
    data: &[u8; 12],
    segment: u32,
    out: &mut MaybeUninit<Header>,
) -> bool {
    let Some(frame) = control::header(data, 2048) else {
        return false;
    };
    out.write(frame);
    frame.subframe(segment as usize)
}

/// # Safety
/// Exclusively lend the sixteen bytes following the transmit SDPCM header.
// SAFETY: ControlLink::exchange reserves the complete BCDC header.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_pack_bcdc(
    out: &mut MaybeUninit<[u8; 16]>,
    command: u32,
    bytes: u32,
    id: u16,
    set: bool,
) {
    out.write(control::pack_bcdc(command, bytes, id, set));
}

/// # Safety
/// Lend the sixteen initialized header bytes immutably and an aligned,
/// exclusively writable, disjoint status word.
// SAFETY: native/control.hpp checks length and calls only after receive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_match_bcdc(
    data: &[u8; 16],
    command: u32,
    id: u16,
    status: &mut MaybeUninit<u32>,
) -> bool {
    let Some((value, matched)) = control::match_bcdc(data, command, id) else {
        return false;
    };
    status.write(value);
    matched
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The freestanding kernel cannot unwind. Trap again if resumed.
    // The production object check rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
