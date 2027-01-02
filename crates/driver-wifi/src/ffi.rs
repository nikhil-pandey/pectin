//! Firmware records and the freestanding kernel trap.
//! No Rust reference outlives a call or spans native ownership of a DMA buffer.
#![allow(
    unsafe_code,
    reason = "C linkage, borrowed buffers and the kernel trap"
)]

#[cfg(any(test, target_os = "none"))]
use core::mem::MaybeUninit;
use core::mem::{align_of, offset_of, size_of};
#[cfg(any(test, target_os = "none"))]
use pectin_platform_firmware::FDT_MAX;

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

#[cfg(all(target_os = "none", feature = "native"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The freestanding kernel cannot unwind. Trap again if resumed.
    // The production object check rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
