//! Synchronous C linkage for firmware and control adapters.
//! No Rust reference outlives a call or spans native ownership of a DMA buffer.
#![allow(
    unsafe_code,
    reason = "C linkage, borrowed buffers and the kernel trap"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};
#[cfg(any(test, target_os = "none"))]
use pectin_platform_firmware::FDT_MAX;

use crate::control::{self, Glom, Header};
#[cfg(any(test, target_os = "none"))]
use crate::firmware;
use crate::firmware::Descriptor;
#[cfg(any(test, target_os = "none"))]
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

#[cfg(any(test, target_os = "none"))]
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
