//! Synchronous borrows for native/nvstore.hpp and native/identity.hpp.
#![allow(
    unsafe_code,
    reason = "C entry points, borrowed disk and image buffers and the kernel panic trap"
)]

use core::mem::{align_of, offset_of, size_of};
use core::{ptr, slice};

use crate::crc32::crc32;
use crate::journal::{Fields, MetaEntry, MetaPage};

#[cfg(not(target_os = "none"))]
pub(crate) mod host_log;
pub(crate) mod identity;
mod store;

const _: () = {
    assert!(size_of::<Fields>() == 20 && align_of::<Fields>() == 4);
    assert!(offset_of!(Fields, key) == 0 && offset_of!(Fields, slot) == 4);
    assert!(offset_of!(Fields, length) == 8 && offset_of!(Fields, update_count) == 12);
    assert!(offset_of!(Fields, data_crc) == 16);
    assert!(size_of::<MetaEntry>() == 32 && align_of::<MetaEntry>() == 4);
    assert!(offset_of!(MetaEntry, fields) == 0 && offset_of!(MetaEntry, reserved) == 20);

    assert!(size_of::<MetaPage>() == 4096 && align_of::<MetaPage>() == 8);
    assert!(offset_of!(MetaPage, magic) == 0 && offset_of!(MetaPage, version) == 8);
    assert!(offset_of!(MetaPage, page_size) == 12 && offset_of!(MetaPage, generation) == 16);
    assert!(offset_of!(MetaPage, slot_pages) == 24 && offset_of!(MetaPage, slot_count) == 28);
    assert!(offset_of!(MetaPage, image_count) == 32 && offset_of!(MetaPage, flags) == 36);
    assert!(offset_of!(MetaPage, key_check) == 40 && offset_of!(MetaPage, reserved0) == 56);
    assert!(offset_of!(MetaPage, entries) == 72 && offset_of!(MetaPage, reserved1) == 328);
    assert!(offset_of!(MetaPage, crc) == 4092);
};

pub(super) fn checksum(page: &MetaPage) -> u32 {
    // SAFETY: The checked layout contains only initialized integer and byte fields,
    // with explicit reserved bytes and no padding. Borrow through the final CRC offset.
    let bytes = unsafe {
        slice::from_raw_parts(ptr::from_ref(page).cast::<u8>(), offset_of!(MetaPage, crc))
    };
    crc32(bytes)
}

#[cfg(all(target_os = "none", feature = "native"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap again if resumed. The driver link
    // rejects any reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
