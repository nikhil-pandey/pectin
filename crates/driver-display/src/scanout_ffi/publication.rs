// SPDX-License-Identifier: MIT
//! Synchronous cursor DMA and HVS publication under the framebuffer lock.
use super::upload_cursor;
use crate::link::LIST_BASE;
use crate::scanout::publication::{self, Frame, Publication, Storage};
use crate::scanout::{self, CursorPixels, CursorShape, Latch, Light};
use core::mem::{align_of, offset_of, size_of};
use pectin_kernel_iokit::Mapping;

#[repr(C)]
struct Bitmap {
    shadow: *const CursorPixels,
    banks: *mut CursorPixels,
    tint: *const Light,
    address: u64,
    white: u32,
    upload: bool,
}

const _: () = {
    assert!(size_of::<Frame>() == 48 && align_of::<Frame>() == 4);
    assert!(offset_of!(Frame, layout) == 0 && offset_of!(Frame, area) == 12);
    assert!(offset_of!(Frame, width) == 28 && offset_of!(Frame, height) == 32);
    assert!(offset_of!(Frame, port) == 36 && offset_of!(Frame, channel) == 40);
    assert!(offset_of!(Frame, later) == 44 && offset_of!(Frame, secondary) == 45);
    assert!(offset_of!(Frame, blanked) == 46);
    assert!(size_of::<Bitmap>() == 40 && align_of::<Bitmap>() == 8);
    assert!(offset_of!(Bitmap, shadow) == 0 && offset_of!(Bitmap, banks) == 8);
    assert!(offset_of!(Bitmap, tint) == 16 && offset_of!(Bitmap, address) == 24);
    assert!(offset_of!(Bitmap, white) == 32 && offset_of!(Bitmap, upload) == 36);
    assert!(size_of::<Storage>() == 16 && align_of::<Storage>() == 4);
    assert!(offset_of!(Storage, images) == 0 && offset_of!(Storage, current) == 12);
    assert!(LIST_BASE + 4 * (0xfff + 8) <= 0x1a000);
};

// SAFETY: Both modeset callers pass the output selector by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_scanout_list_base(secondary: bool) -> u32 {
    publication::first(secondary)
}

/// # Safety
/// Keep the HVS device window mapped through the last filter write.
// SAFETY: Initialization loads only the selected output's immutable filter.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_scanout_load_filter(hvs: &Mapping, secondary: bool) {
    publication::load_filter(secondary, |offset, value| {
        // SAFETY: Eleven aligned words within the HVS device list window.
        unsafe { hvs.write_shared_device32(offset as usize, value) };
    });
}

/// # Safety
/// Hold fb_lock or exclusive boot ownership. Provide stable frame, shape,
/// tint and private shadow, three disjoint, aligned 64 KiB DMA banks and
/// exclusive initialized storage with indices in 0..3. For an active output
/// also provide a mapped HVS window, channel 0..2 and eight primary words.
// SAFETY: Native commit_planes_locked retains the allocations over hot-plug
// and passes a null mapping for an add-on without an active output.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_scanout_publish(
    hvs: *const Mapping,
    primary: *const [u32; 8],
    frame: &Frame,
    shape: &CursorShape,
    bitmap: &Bitmap,
    storage: &mut Storage,
) -> u32 {
    let upload = |index: u32| {
        // SAFETY: The initialized current bank or available() selects one
        // of the three allocations. Rust borrows only the cached inputs.
        unsafe {
            let bank = bitmap.banks.add(index as usize).cast::<u32>();
            upload_cursor(shape, &*bitmap.shadow, bank, bitmap.white, &*bitmap.tint);
        }
    };
    // SAFETY: The mapping is null for add-ons or live for the entire commit.
    let Some(hvs) = (unsafe { hvs.as_ref() }) else {
        if bitmap.upload {
            upload(storage.current);
        }
        return 0;
    };
    Publication {
        frame,
        // SAFETY: The active primary stays fixed until publication completes.
        primary: unsafe { &*primary },
        shape,
        address: bitmap.address,
        upload: bitmap.upload,
    }
    .commit(
        storage,
        // SAFETY: Only the active and pending registers of this channel.
        |offset| unsafe { hvs.read32(offset as usize) },
        // SAFETY: These aligned stores target only selected list RAM and LPTRS
        // in the live HVS device aperture, outside Rust allocations.
        |offset, value| unsafe { hvs.write_shared_device32(offset as usize, value) },
        upload,
        || {
            // SAFETY: Complete list and pixel writes before arming LPTRS.
            #[cfg(target_arch = "aarch64")]
            unsafe {
                core::arch::asm!("dsb sy", options(nostack, preserves_flags));
            }
        },
    )
}

/// # Safety
/// Supply a mapped HVS bank and the active channel (0..2) under fb_lock.
// SAFETY: The native owner keeps the mapping live until latch observation ends.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_scanout_latch(
    hvs: &Mapping,
    later: bool,
    channel: u32,
    address: u64,
    armed_frame: u32,
) -> Latch {
    scanout::latch(later, channel, LIST_BASE, address, armed_frame, |offset| {
        // SAFETY: Aligned status, head, active and plane reads. The active
        // head is masked to 12 bits and the furthest plane word is 7.
        unsafe { hvs.read32(offset as usize) }
    })
}
