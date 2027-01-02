// SPDX-License-Identifier: MIT
//! Native IOSurface and framebuffer mappings from drivers/display/scanout.hpp.
use crate::scanout::frame::{Access, Canvas, SoftwareFrame};
use crate::scanout::submission::Submission;
use crate::scanout::{Cursor, CursorPixels, CursorShape, Layer, Raster};
use core::mem::{align_of, offset_of, size_of};

#[repr(C)]
pub struct Image {
    pixels: *const u8,
    raster: Raster,
    bytes: u64,
}

#[repr(C)]
pub struct Target {
    pixels: *mut u8,
    raster: Raster,
}

// Both mappings may be shared. Native code accesses the memory directly.
// Rust only borrows the caller's private descriptors and callback table.
#[repr(C)]
pub struct RowAccess {
    read: unsafe extern "C" fn(*const u32) -> u32,
    write: unsafe extern "C" fn(*mut u32, u32),
    copy32: unsafe extern "C" fn(*mut u32, *const u32, u32, u32),
    copy64: unsafe extern "C" fn(*mut u64, *const u64, u32, u64),
    clear32: unsafe extern "C" fn(*mut u32, u32, u32),
    clear64: unsafe extern "C" fn(*mut u64, u32, u64),
}

const _: () = {
    assert!(size_of::<Image>() == 32 && align_of::<Image>() == 8);
    assert!(offset_of!(Image, raster) == 8 && offset_of!(Image, bytes) == 24);
    assert!(
        size_of::<Target>() == 24 && align_of::<Target>() == 8 && offset_of!(Target, raster) == 8
    );
    assert!(size_of::<RowAccess>() == 48 && align_of::<RowAccess>() == 8);
    assert!(offset_of!(RowAccess, read) == 0 && offset_of!(RowAccess, write) == 8);
    assert!(offset_of!(RowAccess, copy32) == 16 && offset_of!(RowAccess, copy64) == 24);
    assert!(offset_of!(RowAccess, clear32) == 32 && offset_of!(RowAccess, clear64) == 40);
    assert!(size_of::<Submission>() == 76 && align_of::<Submission>() == 4);
    assert!(offset_of!(Submission, updates) == 0 && offset_of!(Submission, surfaces) == 4);
    assert!(offset_of!(Submission, desktop) == 20 && offset_of!(Submission, cursor) == 36);
    assert!(offset_of!(Submission, move_cursor) == 72);
    assert!(size_of::<SoftwareFrame>() == 132 && align_of::<SoftwareFrame>() == 4);
    assert!(
        offset_of!(SoftwareFrame, count) == 120 && offset_of!(SoftwareFrame, background) == 124
    );
    assert!(offset_of!(SoftwareFrame, painted) == 128);
};

/// # Safety
/// Keep both mappings live for the call, with readable source bytes and a
/// writable target covering its raster. Callbacks access only their specified
/// spans and must not retain pointers, throw or mutate the descriptors.
unsafe fn render(
    target: &Target,
    image: &Image,
    io: &RowAccess,
    paint: Option<(&mut SoftwareFrame, &Layer)>,
) -> bool {
    let canvas = Canvas {
        source: image.raster,
        target: target.raster,
        bytes: image.bytes,
        input: image.pixels.addr(),
        output: target.pixels.addr(),
    };
    let src = |offset: u64| image.pixels.wrapping_add(offset as usize);
    let dst = |offset: u64| target.pixels.wrapping_add(offset as usize);
    let mut access = |op| {
        match op {
            Access::Source(at) => {
                // SAFETY: The sample lies within the validated source rectangle.
                return unsafe { (io.read)(src(at).cast()) };
            }
            Access::Destination(at) => {
                // SAFETY: The destination sample is in a validated output row.
                return unsafe { (io.read)(dst(at).cast()) };
            }
            Access::Write(at, value) => {
                // SAFETY: Canvas checks the output alignment, pitch and rectangle.
                unsafe { (io.write)(dst(at).cast(), value) };
            }
            Access::Copy32 {
                from,
                to,
                count,
                alpha,
            } => {
                // SAFETY: The aligned single-word span fits both equal-width rows.
                unsafe { (io.copy32)(dst(to).cast(), src(from).cast(), count, alpha) };
            }
            Access::Copy64 {
                from,
                to,
                count,
                alpha,
            } => {
                // SAFETY: Both addresses are 8-byte aligned and only complete
                // pairs within the accepted row are included.
                unsafe { (io.copy64)(dst(to).cast(), src(from).cast(), count, alpha) };
            }
            Access::Clear32 { to, count, pixel } => {
                // SAFETY: The validated pitch covers these whole pixels.
                unsafe { (io.clear32)(dst(to).cast(), count, pixel) };
            }
            Access::Clear64 { to, count, pixel } => {
                // SAFETY: This row is 8-byte aligned and count excludes any tail.
                unsafe { (io.clear64)(dst(to).cast(), count, pixel) };
            }
        }
        0
    };
    match paint {
        Some((frame, plane)) => frame.paint(&canvas, plane, &mut access),
        None => canvas.copy_boot_frame(&mut access),
    }
}

/// # Safety
/// Lend private descriptors, a live callback table and both boot mappings
/// covering their stated sizes until return.
// SAFETY: prepare_boot_frame retains the mapped source through this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_boot_frame(
    target: &Target,
    image: &Image,
    io: &RowAccess,
) -> bool {
    // SAFETY: The native owner lends only the two complete boot mappings.
    unsafe { render(target, image, io, None) }
}

/// # Safety
/// Lend private descriptors, a live callback table and both complete mappings.
/// Supply an exclusive initialized frame and an independent copy of its plane.
// SAFETY: paint_surface retains the IOSurface and the current back buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_paint(
    target: &Target,
    image: &Image,
    io: &RowAccess,
    frame: &mut SoftwareFrame,
    plane: &Layer,
) -> bool {
    // SAFETY: The mappings stay live until paint_surface releases them.
    unsafe { render(target, image, io, Some((frame, plane))) }
}

/// # Safety
/// Pass null or a live initialized, word-aligned request of the indicated
/// size and an independent initialized frame with its previous background.
// SAFETY: The framebuffer client supplies its local frame and request.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_software(
    words: *const [u32; 0x108 / 4],
    bytes: u32,
    frame: &mut SoftwareFrame,
) {
    // SAFETY: Decode checks the byte count and excludes routed records
    // before this closure borrows the prefix of a non-null legacy request.
    frame.decode(bytes, || unsafe { words.as_ref() });
}

/// # Safety
/// Supply an immutable 26B131 request and a disjoint zeroed submission.
// SAFETY: The native caller checks the full request size before decoding.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_scanout_decode(
    record: &[u32; 0x154 / 4],
    routed: bool,
    submission: &mut Submission,
) -> bool {
    submission.decode(record, routed)
}

/// # Safety
/// Supply the accepted record and the client's four exclusive surface IDs.
// SAFETY: The caller holds the client lock again before updating history.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_scanout_remember(submission: &Submission, previous: &mut [u32; 4]) {
    submission.remember(previous);
}

/// # Safety
/// Lend the initialized cursor and mapping metadata until return.
// SAFETY: submit_cursor retains the mapped surface, if any, across validation.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_scanout_cursor_visible(
    cursor: &Cursor,
    image: &Image,
    format: u32,
) -> bool {
    cursor.visible(image.pixels.addr(), image.raster, image.bytes, format)
}

/// # Safety
/// Hold fb_lock and supply private initialized geometry and a null or
/// exclusive 128x128 shadow. A present cursor must have passed validation
/// for this live IOSurface. The callback reads one aligned pixel at a time.
// SAFETY: submit_cursor retains the surface and mapping until after the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_scanout_cursor_refresh(
    shape: &mut CursorShape,
    shadow: *mut CursorPixels,
    cursor: Option<&Cursor>,
    image: &Image,
    io: &RowAccess,
) -> u32 {
    let Some(cursor) = cursor else {
        return shape.hide();
    };
    // SAFETY: The driver allocates and zeroes the complete private shadow.
    let Some(shadow) = (unsafe { shadow.as_mut() }) else {
        return shape.hide();
    };
    shape.refresh(shadow, cursor, image.raster.pitch, |offset| {
        let pixel = image.pixels.wrapping_add(offset as usize).cast();
        // SAFETY: Each offset lies within the validated source rectangle.
        // The native callback reads the shared pixels without a Rust borrow.
        unsafe { (io.read)(pixel) }
    })
}
