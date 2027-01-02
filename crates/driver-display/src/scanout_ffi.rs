// SPDX-License-Identifier: MIT
//! Synchronous calls from native/scanout_policy.hpp. Native code owns the
//! locks. No mapping or shared state borrow survives a sleep or return.
#![allow(
    unsafe_code,
    reason = "C linkage, console requests, IOSurface row access and cursor DMA stores"
)]

use crate::scanout::direct::{Command, Framebuffer, Request, ScanoutBuffer};
use crate::scanout::stats::{
    ConversionEvent, ConversionState, CopyResult, CopyTiming, Counters, Presentation, Rejection,
    observe,
};
use crate::scanout::{self, Request as TintRequest, *};
use core::ffi::c_void;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};

const _: () = {
    assert!(size_of::<Request>() == 16 && align_of::<Request>() == 8);
    assert!(offset_of!(Request, argument) == 0 && offset_of!(Request, words) == 8);
    assert!(offset_of!(Request, valid) == 12);
    assert!(size_of::<Framebuffer>() == 32 && align_of::<Framebuffer>() == 8);
    assert!(offset_of!(Framebuffer, physical) == 0 && offset_of!(Framebuffer, width) == 8);
    assert!(offset_of!(Framebuffer, height) == 12 && offset_of!(Framebuffer, stride) == 16);
    assert!(offset_of!(Framebuffer, size) == 20 && offset_of!(Framebuffer, hdr_white) == 24);
    assert!(size_of::<Command>() == 24 && align_of::<Command>() == 4);
    assert!(offset_of!(Command, action) == 0 && offset_of!(Command, surface) == 4);
    assert!(offset_of!(Command, value) == 8 && offset_of!(Command, argument) == 12);
    assert!(offset_of!(Command, detail) == 16 && offset_of!(Command, display) == 20);
    assert!(size_of::<ScanoutBuffer>() == 112 && align_of::<ScanoutBuffer>() == 8);
    assert!(offset_of!(ScanoutBuffer, index) == 0 && offset_of!(ScanoutBuffer, front) == 4);
    assert!(offset_of!(ScanoutBuffer, physical) == 8 && offset_of!(ScanoutBuffer, size) == 16);
    assert!(offset_of!(ScanoutBuffer, hdr_white) == 20 && offset_of!(ScanoutBuffer, tint) == 24);
    assert!(offset_of!(ScanoutBuffer, colors) == 32);
    assert!(size_of::<Rect>() == 16 && align_of::<Rect>() == 4);
    assert!(size_of::<Raster>() == 12 && align_of::<Raster>() == 4);
    assert!(size_of::<Samples>() == 20 && align_of::<Samples>() == 4);
    assert!(size_of::<Layer>() == 40 && align_of::<Layer>() == 4);
    assert!(size_of::<Plane>() == 80 && align_of::<Plane>() == 4);
    assert!(size_of::<Output>() == 16 && align_of::<Output>() == 4);
    assert!(size_of::<ScanoutArm>() == 16 && align_of::<ScanoutArm>() == 8);
    assert!(offset_of!(ScanoutArm, ptr0) == 8 && offset_of!(ScanoutArm, ptr1) == 12);
    assert!(
        Latch::Pending as u8 == 0 && Latch::Uncertain as u8 == 1 && Latch::Confirmed as u8 == 2
    );
    assert!(size_of::<Cursor>() == 36 && align_of::<Cursor>() == 4);
    assert!(size_of::<CursorShape>() == 24 && align_of::<CursorShape>() == 4);
    assert!(offset_of!(CursorShape, width) == 16 && offset_of!(CursorShape, height) == 20);
    assert!(size_of::<CursorPixels>() == 65536);
    use ConversionEvent::*;
    assert!(size_of::<ConversionEvent>() == 4);
    assert!(Rejected as u32 == 0 && Copied as u32 == 1 && Failed as u32 == 2);
    assert!(Expired as u32 == 3 && Superseded as u32 == 4 && Early as u32 == 5);
    assert!(OtherHeld as u32 == 6 && Acquire as u32 == 7);
    assert!(size_of::<ConversionState>() == 2 && align_of::<ConversionState>() == 1);
    assert!(offset_of!(ConversionState, early_swap) == 1);
    assert!(size_of::<CopyResult>() == 1 && align_of::<CopyResult>() == 1);
    assert!(CopyResult::Done as u8 == 0 && CopyResult::Fault as u8 == 1);
    assert!(CopyResult::InvalidTarget as u8 == 2 && CopyResult::NoSurface as u8 == 3);
    assert!(
        CopyResult::Unsupported as u8 == 4
            && CopyResult::NoConversion as u8 == 5
            && CopyResult::Mapping as u8 == 6
    );
    assert!(size_of::<CopyTiming>() == 16 && offset_of!(CopyTiming, buffers_us) == 8);
    assert!(size_of::<Rejection<u64>>() == 88 && align_of::<Rejection<u64>>() == 8);
    assert!(
        offset_of!(Rejection<u64>, before_acquire) == 40
            && offset_of!(Rejection<u64>, resolve_us) == 80
    );
    assert!(size_of::<Counters>() == 152 && align_of::<Counters>() == 8);
    assert!(offset_of!(Counters, rejection) == 64);
    assert!(size_of::<Presentation<u64>>() == 152 && align_of::<Presentation<u64>>() == 8);
    assert!(offset_of!(Presentation<u64>, rejection) == 64);
    assert!(size_of::<Receipts>() == 12 && align_of::<Receipts>() == 4);
    assert!(size_of::<Awaited>() == 104 && align_of::<Awaited>() == 4);
    assert!(size_of::<SurfaceDisplays>() == 260 && align_of::<SurfaceDisplays>() == 4);
    assert!(size_of::<TintRequest>() == 4 && align_of::<TintRequest>() == 4);
    assert!(
        TintRequest::Bad as u32 == 0
            && TintRequest::Zero as u32 == 1
            && TintRequest::Set as u32 == 2
    );
    assert!(size_of::<Matrix>() == 72 && align_of::<Matrix>() == 8);
    assert!(size_of::<ColorFilter>() == 136 && align_of::<ColorFilter>() == 8);
    assert!(offset_of!(ColorFilter, matrix) == 32 && offset_of!(ColorFilter, location) == 128);
    assert!(size_of::<Colors>() == 80 && align_of::<Colors>() == 8);
    assert!(offset_of!(Colors, contrast) == 72 && offset_of!(Colors, inverted) == 76);
    assert!(size_of::<Light>() == 44 && align_of::<Light>() == 4);
    assert!(
        offset_of!(Light, contrast) == 36
            && offset_of!(Light, inverted) == 40
            && offset_of!(Light, on) == 41
    );
    assert!(size_of::<Display>() == 256 && align_of::<Display>() == 8);
    assert!(offset_of!(Display, client) == 144 && offset_of!(Display, colors) == 152);
    assert!(offset_of!(Display, id) == 232 && offset_of!(Display, since) == 248);
    assert!(size_of::<Displays>() == 520 && offset_of!(Displays, issued) == 512);
    assert!(size_of::<Again>() == 8 && offset_of!(Again, swapped) == 4);
};

/// # Safety
/// Lend the initialized first scalar or null for an empty request.
// SAFETY: The service owns the input until return. Copy it before any
// mapping, wait or write through a possibly overlapping output buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_request(
    selector: u32,
    input: Option<&u64>,
    capacity: u32,
) -> Request {
    Request::decode(selector, input.copied(), capacity)
}

/// # Safety
/// Lend the local snapshot and a separate five or six word output.
// SAFETY: The native service uses the length returned for FRAMEBUFFER_INFO.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_framebuffer_reply(
    fb: &Framebuffer,
    generation: u32,
    out: *mut MaybeUninit<u64>,
    words: u32,
) {
    // SAFETY: The validated word count fits the IOKit scalar output.
    fb.reply(generation, unsafe {
        core::slice::from_raw_parts_mut(out, words as usize)
    });
}

/// # Safety
/// Lend the acquisition result and a separate four or five word output.
// SAFETY: The native service uses the length returned for ACQUIRE.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_acquired(
    buffer: &ScanoutBuffer,
    address: u32,
    handle: u32,
    out: *mut MaybeUninit<u64>,
    words: u32,
) {
    // SAFETY: The validated word count fits the IOKit scalar output.
    buffer.acquired(address, handle, unsafe {
        core::slice::from_raw_parts_mut(out, words as usize)
    });
}

/// # Safety
/// Lend up to the first six initialized IOKit scalars for this call, or null
/// for no input. The local command must be writable and disjoint from them.
// SAFETY: The service uses the decoded command only on success.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_direct(
    input: *const u64,
    count: u32,
    capacity: u32,
    out: &mut MaybeUninit<Command>,
) -> bool {
    if input.is_null() || count < 3 {
        return false;
    }
    // SAFETY: The native request owns this bounded prefix until return.
    let words = unsafe { core::slice::from_raw_parts(input, count.min(6) as usize) };
    direct::decode(words, capacity, out).is_some()
}

/// # Safety
/// Supply a live tint snapshot and a separate 12-word output buffer.
// SAFETY: The Tint command requires this capacity before calling tint_of.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_tint_reply(
    colors: &Colors,
    tint: u32,
    white: u32,
    out: &mut [MaybeUninit<u64>; 12],
) {
    colors.tint_reply(tint, white, out);
}

/// # Safety
/// Lend the initialized buffer after a successful acquisition and mapping,
/// with a separate writable output of at least 15 words.
// SAFETY: Acquire and Again both validate the destination before mapping.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_direct_reply(
    buffer: &ScanoutBuffer,
    lost: bool,
    address: u32,
    handle: u32,
    out: &mut [MaybeUninit<u64>; 15],
) {
    buffer.reply(lost, address, handle, out);
}

// IOSurface mappings may also be accessible to other processes. Never
// borrow their contents as Rust slices or dereference the pixel pointers.
#[repr(C)]
pub struct RowAccess {
    read: unsafe extern "C" fn(*const u32, u32) -> u32,
    write: unsafe extern "C" fn(*mut u32, u32, u32),
    copy_opaque: unsafe extern "C" fn(*mut u32, *const u32, u32),
}

const _: () = {
    assert!(size_of::<RowAccess>() == 24 && align_of::<RowAccess>() == 8);
    assert!(offset_of!(RowAccess, write) == 8 && offset_of!(RowAccess, copy_opaque) == 16);
};

/// # Safety
/// The native callbacks must be live, non-throwing and able to access the
/// input and output rows for the indicated pixel counts until return.
// SAFETY: Canvas::draw validates both rectangles and pitches. The native
// caller keeps the firmware mapping or retained IOSurface and target live
// through the synchronous draw, and publishes the frame only afterward.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_draw_row(
    src: *const u32,
    dst: *mut u32,
    input: u32,
    width: u32,
    opaque: bool,
    access: &RowAccess,
) {
    if src.is_null()
        || dst.is_null()
        || !src.is_aligned()
        || !dst.is_aligned()
        || input == 0
        || input > i32::MAX as u32
        || width > i32::MAX as u32
    {
        return;
    }
    scanout::draw_row(
        input,
        width,
        opaque,
        // SAFETY: The sampling quotient for x < width is below input.
        |i| unsafe { (access.read)(src, i) },
        // SAFETY: Only nontransparent blends read the current x < width.
        |i| unsafe { (access.read)(dst, i) },
        // SAFETY: Each destination index is below width.
        |i, pixel| unsafe { (access.write)(dst, i, pixel) },
        // SAFETY: Only same-size opaque rows use the native pair loop.
        |count| unsafe { (access.copy_opaque)(dst, src, count) },
    );
}

/// # Safety
/// Supply an exclusive, aligned output until return.
// SAFETY: SoftwareFrame::paint supplies a local rectangle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_extent(
    area: Rect,
    width: u32,
    height: u32,
    out: &mut MaybeUninit<Rect>,
) {
    out.write(area.extent(width, height));
}

/// # Safety
/// Supply an exclusive, aligned output until return.
// SAFETY: hvs::inset supplies a local rectangle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_inset(
    area: Rect,
    width: u32,
    height: u32,
    out: &mut MaybeUninit<Rect>,
) {
    out.write(area.inset(width, height));
}

/// # Safety
/// Supply an exclusive, aligned output until return.
// SAFETY: Raster passes the output mode by value and a local result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_layout(
    w: u32,
    h: u32,
    output: Raster,
    capacity: u32,
    direct: bool,
    out: &mut MaybeUninit<Raster>,
) {
    out.write(if direct {
        Raster::for_direct(w, h, output)
    } else {
        Raster::for_copy(w, h, output, capacity)
    });
}

// SAFETY: Both raster layouts are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_scanout_scaled(raster: Raster, output: Raster) -> bool {
    raster.scaled(output)
}

// SAFETY: Canvas passes geometry and capacity, without borrowing the mappings.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_scanout_drawable(
    image: Raster,
    bytes: u64,
    target: Raster,
    from: Rect,
    to: Rect,
) -> bool {
    scanout::drawable(image, bytes, target, from, to)
}

/// # Safety
/// Supply an exclusive, aligned output until return.
// SAFETY: The constructor lends its storage before initialization.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_samples(
    input: u32,
    output: u32,
    out: &mut MaybeUninit<Samples>,
) {
    out.write(Samples::new(input, output));
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The sampler is local to the calling loop.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_advance(samples: &mut Samples) {
    samples.advance();
}

// SAFETY: The caller retains the volatile framebuffer.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_scanout_bgra(rgba: u32) -> u32 {
    scanout::bgra(rgba)
}

/// # Safety
/// Supply the initialized first 0x154 bytes and an exclusive disjoint output.
// SAFETY: The desktop path passes a full 26B131 record and a local result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_destination(
    record: &[u32; 0x154 / 4],
    layer: u32,
    out: &mut MaybeUninit<Rect>,
) {
    out.write(scanout::destination(record, layer));
}

/// # Safety
/// Supply the initialized record prefix, three exclusive planes and a separate background word.
// SAFETY: The constructor checks the record size and initializes all three planes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_software(
    words: &[u32; 0x108 / 4],
    planes: &mut [Layer; 3],
    background: &mut u32,
) -> u32 {
    software_frame(words, planes, background)
}

/// # Safety
/// Supply the mapped channel, list base and a live non-throwing HVS word reader under fb_lock.
// SAFETY: The native display owner keeps the HVS mapping live for the synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_latch(
    later: bool,
    channel: u32,
    list_base: u32,
    address: u64,
    armed_frame: u32,
    read: unsafe extern "C" fn(u32) -> u32,
) -> Latch {
    scanout::latch(later, channel, list_base, address, armed_frame, |offset| {
        // SAFETY: The driver supplies the channel and list window. The active
        // head is masked to 12 bits and the furthest plane read is word 7.
        unsafe { read(offset) }
    })
}

// SAFETY: The caller copies the two physical addresses and the existing pointer word.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_scanout_arm(
    index: u32,
    firmware: u64,
    second: u64,
    ptr0: u32,
) -> ScanoutArm {
    scanout::arm(index, firmware, second, ptr0)
}

// SAFETY: The filter index is passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_scanout_coefficient(i: u32) -> u32 {
    coefficient_word(i)
}

/// # Safety
/// Supply an immutable eight-word base and an exclusive disjoint plane.
// SAFETY: Desktop borrows a base image and its own initialized output storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_desktop(
    plane: &mut Plane,
    base: &[u32; 8],
    source: Raster,
    output: Output,
    area: Rect,
) {
    plane.desktop(base, source, output, area);
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The DMA address is numeric. Cursor geometry is passed by value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_cursor_plane(
    plane: &mut Plane,
    rect: Rect,
    source: Rect,
    output: Output,
    address: u64,
    control: u32,
) {
    plane.cursor(rect, source, output, address, control);
}

// SAFETY: The cursor width is passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_scanout_row_bytes(width: u32) -> u32 {
    scanout::row_bytes(width)
}

/// # Safety
/// Supply the initialized first 0x154 bytes and a disjoint exclusive result.
// SAFETY: Only the full 26B131 request path calls Update::read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_cursor_read(
    words: &[u32; 0x154 / 4],
    out: &mut MaybeUninit<Cursor>,
) {
    out.write(Cursor::read(words));
}

/// # Safety
/// Supply initialized immutable state for the call.
// SAFETY: Update::accepts lends the decoded cursor, never the surface memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_accepts(
    cursor: &Cursor,
    image: Raster,
    bytes: u64,
    format: u32,
) -> bool {
    cursor.accepts(image, bytes, format)
}

/// # Safety
/// Lend a distinct, private initialized shadow and geometry under fb_lock.
/// The update must have passed accepts() for this pitch and live IOSurface.
/// The callback reads a single aligned pixel at the given byte offset.
// SAFETY: submit_cursor keeps the surface mapped and the lock held until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_cursor_refresh(
    shape: &mut CursorShape,
    shadow: &mut CursorPixels,
    cursor: &Cursor,
    pixels: *const u8,
    pitch: u32,
    read: unsafe extern "C" fn(*const u8, u64) -> u32,
) -> u32 {
    // SAFETY: Only offsets in the accepted rectangle reach the callback.
    // The shared IOSurface is never borrowed or dereferenced by Rust.
    shape.refresh(shadow, cursor, pitch, |offset| unsafe {
        read(pixels, offset)
    })
}

/// # Safety
/// Supply a full, word-aligned cursor DMA bank available for writes, disjoint
/// from the private shadow, geometry and tint for the duration of this call.
unsafe fn upload_cursor(
    shape: &CursorShape,
    shadow: &CursorPixels,
    bank: *mut u32,
    white: u32,
    tint: &Light,
) {
    if !(1..=128).contains(&shape.width) || !(1..=128).contains(&shape.height) {
        return;
    }
    shape.upload(shadow, white, tint, |index, pixel| {
        // SAFETY: At most 128 rows with an aligned stride of at most 128
        // words fit this bank. The caller orders stores before publication.
        unsafe { bank.add(index).write_volatile(pixel) }
    });
}

/// # Safety
/// Keep the initialized shadow, geometry and tint stable under fb_lock.
/// Provide an aligned, disjoint 64 KiB cursor bank and publish it only after
/// all stores complete.
// SAFETY: upload_pointer passes the selected bank within cursor_memory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_cursor_upload(
    shape: &CursorShape,
    shadow: &CursorPixels,
    bank: *mut u32,
    white: u32,
    tint: &Light,
) {
    // SAFETY: The selected bank and cached shadow obey the contract above.
    unsafe { upload_cursor(shape, shadow, bank, white, tint) }
}

#[cfg(test)]
pub(crate) fn upload_to_array(
    shape: &CursorShape,
    shadow: &CursorPixels,
    bank: &mut CursorPixels,
    white: u32,
    tint: &Light,
) {
    // SAFETY: The exclusive array has the same alignment and size as one bank.
    unsafe { upload_cursor(shape, shadow, bank.as_mut_ptr(), white, tint) }
}

/// # Safety
/// Supply initialized immutable state for the call.
// SAFETY: Storage owns exactly three initialized image indices.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_available(
    images: &[u32; 3],
    live: u32,
    pending: u32,
) -> u32 {
    scanout::available(images, live, pending)
}

/// # Safety
/// Hold the framebuffer lock and lend two separate initialized totals.
/// Pass the armed count by value because native diagnostics also read it.
// SAFETY: Only the framebuffer owner updates the two observation counters.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_observe(
    armed: u64,
    confirmed: &mut u64,
    uncertain: &mut u64,
    arm: bool,
    observed: bool,
) -> u64 {
    observe(armed, confirmed, uncertain, arm, observed)
}

/// # Safety
/// Keep the counters live and access them only atomically after initialization.
/// The initialized destination must be separate and exclusively borrowed.
// SAFETY: The reader writes to its own copy after dropping the framebuffer lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_snapshot(stats: &Counters, out: &mut Presentation<u64>) {
    stats.snapshot(out);
}

/// # Safety
/// Hold the presentation lock for the flags and lend a separate live counter
/// block accessed only atomically. Pass a declared ConversionEvent.
// SAFETY: The sensor thread reads only the counters, never the exclusive flags.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_conversion(
    state: &mut ConversionState,
    stats: &Counters,
    event: ConversionEvent,
) -> bool {
    state.update(stats, event)
}

/// # Safety
/// Lend exclusive flags under the presentation lock and separate initialized
/// counters accessed only atomically. Use a declared CopyResult.
// SAFETY: The caller measured the waits while preparing one rejected copy.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_rejection(
    state: &mut ConversionState,
    stats: &Counters,
    reason: CopyResult,
    present: u64,
    acquire: u64,
    waits: CopyTiming,
    total: u64,
    before_acquire: bool,
) {
    if before_acquire {
        state.reject_before_acquire(stats, present, waits, total);
    } else {
        stats.record(reason, present, acquire, waits, total);
        state.update(stats, ConversionEvent::Rejected);
    }
}

/// # Safety
/// Hold the presentation lock for the flags and supply a separate live
/// counter block accessed only atomically.
// SAFETY: The client passes DirectDraw by value after checking the current buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_finish(
    state: &mut ConversionState,
    stats: &Counters,
    current: bool,
    draw: u32,
) {
    state.finish(stats, current, draw);
}

// SAFETY: FlipWait passes a step count and duration by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_scanout_sleep_us(left: u32, remaining: u64) -> u64 {
    scanout::sleep_us(left, remaining)
}

// SAFETY: FlipWait passes only a step count and wake reason.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_scanout_woke(left: u32, interrupt: bool) -> u32 {
    scanout::woke(left, interrupt)
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The framebuffer client serializes begin and submission.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_begin(receipts: &mut Receipts) -> u32 {
    receipts.begin()
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The client serializes claims with receipt updates.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_claim(receipts: &mut Receipts, ticket: u64) -> bool {
    receipts.claim(ticket)
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The client serializes completion with receipt updates.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_complete(receipts: &mut Receipts, ticket: u32) {
    receipts.complete(ticket);
}

/// # Safety
/// Supply initialized immutable state for the call.
// SAFETY: The client serializes polling with receipt updates.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_ready(receipts: &Receipts, ticket: u64, mode: u64) -> bool {
    receipts.ready(ticket, mode)
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The swap lock protects the bounded picture list.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_open(swaps: &mut Awaited, surface: u32) -> u32 {
    swaps.open(surface)
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The swap lock serializes updates of display masks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_defer(
    swaps: &mut Awaited,
    surface: u32,
    display: u32,
) -> bool {
    swaps.defer(surface, display)
}

/// # Safety
/// Supply initialized immutable state for the call.
// SAFETY: The caller holds the swap lock while reading display masks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_displays(swaps: &Awaited, surface: u32) -> u32 {
    swaps.displays(surface).unwrap_or(0)
}

/// # Safety
/// Supply initialized immutable state for the call.
// SAFETY: The caller holds the swap lock while querying a ticket.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_waiting(swaps: &Awaited, ticket: u32) -> bool {
    swaps.waiting(ticket)
}

/// # Safety
/// Supply exclusive initialized state and a separate initialized output mask.
// SAFETY: The caller holds the swap lock and provides an independent mask.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_close(
    swaps: &mut Awaited,
    ticket: u32,
    displays: &mut u32,
) -> bool {
    swaps.close_into(ticket, displays)
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The swap lock protects the surface history.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_swapped(
    known: &mut SurfaceDisplays,
    surface: u32,
    display: u32,
) {
    known.swapped(surface, display);
}

/// # Safety
/// Supply initialized immutable state for the call.
// SAFETY: The caller holds the swap lock during display lookup.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_find(known: &SurfaceDisplays, surface: u32) -> u32 {
    known.find(surface)
}

static TEXT_CONSOLE: TextConsole = TextConsole::new();

/// # Safety
/// Supply the live platform service, its writable PE_Video and the synchronous,
/// non-throwing IOPlatformExpert::setConsoleInfo operation.
// SAFETY: set_boot_console retains its service and video throughout the move.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_console(
    platform: *mut c_void,
    video: *mut c_void,
    request: unsafe extern "C" fn(*mut c_void, *mut c_void, u32) -> i32,
) {
    TEXT_CONSOLE.move_to(video, |info, operation| {
        // SAFETY: Only text mode receives the caller's PE_Video. The release
        // and acquire requests use null as required by the native interface.
        unsafe { request(platform, info.unwrap_or(core::ptr::null_mut()), operation) };
    });
}

/// # Safety
/// Supply a live, non-throwing callback for the platform's release operation.
// SAFETY: stop_text_console looks up the platform only after it wins the exchange.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_console_stop(release: unsafe extern "C" fn(u32)) {
    TEXT_CONSOLE.stop(|operation| {
        // SAFETY: The callback takes only the release code by value.
        unsafe { release(operation) }
    });
}

// The 26B131 color requests carry unaligned, inline IOKit payloads. Copy
// only the expected size, then validate the copy before changing the output.
pub(crate) struct ColorInput<'a> {
    data: *const c_void,
    bytes: u32,
    borrowed: core::marker::PhantomData<&'a [u8]>,
}

impl<'a> ColorInput<'a> {
    #[cfg(test)]
    pub(crate) fn fixture(data: Option<&'a [u8]>, bytes: u32) -> Self {
        if let Some(buffer) = data {
            assert!(buffer.len() >= bytes as usize);
        }
        let ptr = data.map_or(core::ptr::null(), |buffer| buffer.as_ptr().cast());
        // SAFETY: The slice covers the supplied count, or this is a null request.
        unsafe { Self::new(ptr, bytes) }
    }

    /// # Safety
    /// For a matching payload size, a non-null input must point to that many
    /// initialized bytes readable for the lifetime of this request.
    unsafe fn new(data: *const c_void, bytes: u32) -> Self {
        Self {
            data,
            bytes,
            borrowed: core::marker::PhantomData,
        }
    }

    fn payload<const N: usize>(&self) -> Option<&[u8; N]> {
        if self.data.is_null() || self.bytes as usize != N {
            return None;
        }
        // SAFETY: IOKit owns the initialized inline bytes until the request
        // returns. The checked array needs only byte alignment.
        Some(unsafe { &*self.data.cast::<[u8; N]>() })
    }

    pub(crate) fn matrix(&self, location: u64, out: &mut Matrix) -> TintRequest {
        if location != 9 {
            return TintRequest::Bad;
        }
        self.payload()
            .map_or(TintRequest::Bad, |bytes| Matrix::receive(bytes, out))
    }

    pub(crate) fn filter(&self, out: &mut Matrix) -> TintRequest {
        self.payload()
            .map_or(TintRequest::Bad, |bytes| ColorFilter::receive(bytes, out))
    }

    pub(crate) fn contrast(&self, out: &mut u32) -> bool {
        let Some(value) = self
            .payload()
            .and_then(|bytes| scanout::contrast(u32::from_le_bytes(*bytes)))
        else {
            return false;
        };
        *out = value;
        true
    }
}

/// # Safety
/// Supply a distinct initialized output and a null or readable inline payload.
// SAFETY: The native SetMatrix case owns both buffers until return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_matrix(
    location: u64,
    data: *const c_void,
    bytes: u32,
    out: &mut Matrix,
) -> TintRequest {
    // SAFETY: The input is live for this synchronous copy.
    unsafe { ColorInput::new(data, bytes) }.matrix(location, out)
}

/// # Safety
/// Supply a distinct initialized output and a null or readable inline payload.
// SAFETY: The native SwapSetColorMatrix case keeps the request live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_filter(
    data: *const c_void,
    bytes: u32,
    out: &mut Matrix,
) -> TintRequest {
    // SAFETY: The input is live for this synchronous copy.
    unsafe { ColorInput::new(data, bytes) }.filter(out)
}

/// # Safety
/// Supply a distinct initialized output and a null or readable inline payload.
// SAFETY: The native SetContrast case supplies a private initialized level.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_contrast(
    data: *const c_void,
    bytes: u32,
    out: &mut u32,
) -> bool {
    // SAFETY: The input is live for this synchronous copy.
    unsafe { ColorInput::new(data, bytes) }.contrast(out)
}

/// # Safety
/// Supply immutable colors and an exclusive initialized disjoint light.
// SAFETY: The Light constructor initializes all fields before borrowing them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_light(colors: &Colors, out: &mut Light) {
    out.set(colors);
}

/// # Safety
/// Supply exclusive initialized displays and a disjoint immutable matrix.
// SAFETY: The swap lock protects display state. The client is an opaque number.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_give_matrix(
    displays: &mut Displays,
    which: u32,
    source: u32,
    matrix: &Matrix,
    client: usize,
    now: u64,
) -> bool {
    displays.give_matrix(which, source, matrix, client, now)
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The swap lock protects display state. The client is an opaque number.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_give_tone(
    displays: &mut Displays,
    which: u32,
    source: u32,
    value: u32,
    client: usize,
    now: u64,
) -> bool {
    displays.give_tone(which, source, value, client, now)
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The caller holds the swap lock through client departure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_leave(
    displays: &mut Displays,
    which: u32,
    client: usize,
    now: u64,
) -> bool {
    displays.leave(which, client, now)
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The swap lock protects the selected display.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_show(
    display: &mut Display,
    surface: u32,
    id: u32,
    now: u64,
) {
    display.show(surface, id, now);
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The swap lock protects changes to both display records.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_drawn(displays: &mut Displays, surface: u32) {
    displays.drawn(surface);
}

/// # Safety
/// Lend the selected display and the picture list under the swaps lock.
// SAFETY: Both immutable borrows end before the caller unlocks and samples the clock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_may_draw_again(
    display: &Display,
    swaps: &Awaited,
    surface: u32,
) -> bool {
    display.may_draw_again(swaps, surface)
}

/// # Safety
/// Pass null before the wait and a live copy of the waited sequence afterward.
// SAFETY: The caller holds the presentation lock. The copy lives on its stack.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_waiting_for_job(
    state: u32,
    sequence: u64,
    waited: Option<&u64>,
) -> bool {
    scanout::waiting_for_job(state, sequence, waited.copied())
}

#[repr(C)]
pub struct TintCallbacks {
    owned: unsafe extern "C" fn(*mut c_void) -> bool,
    on: unsafe extern "C" fn(u32) -> bool,
    activity: unsafe extern "C" fn(u32, &mut u32) -> u64,
    now: unsafe extern "C" fn() -> u64,
    sleep: unsafe extern "C" fn(bool) -> bool,
}

const _: () = {
    assert!(size_of::<TintWait>() == 4 && align_of::<TintWait>() == 4);
    assert!(TintWait::Found as u32 == 0 && TintWait::Closed as u32 == 1);
    assert!(TintWait::Interrupted as u32 == 2);
    assert!(size_of::<TintCallbacks>() == 40 && align_of::<TintCallbacks>() == 8);
    assert!(offset_of!(TintCallbacks, owned) == 0 && offset_of!(TintCallbacks, on) == 8);
    assert!(offset_of!(TintCallbacks, activity) == 16 && offset_of!(TintCallbacks, now) == 24);
    assert!(offset_of!(TintCallbacks, sleep) == 32);
};

/// # Safety
/// Hold the swap lock. Keep both global records initialized and at fixed
/// addresses. Only sleep may release the lock, and must reacquire it before
/// returning. Supply synchronous, non-throwing callbacks and distinct local
/// input and output records that stay private across the wait.
// SAFETY: tint_wait supplies its task and the two native globals under g_swaps_lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_tint_wait(
    displays: *const Displays,
    swaps: *const Awaited,
    given_up: &[u32; 2],
    which: &mut u32,
    task: *mut c_void,
    callbacks: &TintCallbacks,
) -> TintWait {
    wait_for_tint(
        which,
        // SAFETY: The callback only compares the task with the current owner.
        || unsafe { (callbacks.owned)(task) },
        || {
            // SAFETY: The monotonic clock is callable under the swap lock.
            let now = unsafe { (callbacks.now)() };
            // SAFETY: The caller owns the lock for this poll. Both references
            // end here before sleep lets another thread modify the records.
            let (displays, swaps) = unsafe { (&*displays, &*swaps) };
            displays.next(
                swaps,
                given_up,
                now,
                // SAFETY: Only indices of the two displays can reach this callback.
                |i| unsafe { (callbacks.on)(i) },
                |i| {
                    let mut state = 0;
                    // SAFETY: The native callback samples one valid display
                    // and fills the local state without retaining its address.
                    let age = unsafe { (callbacks.activity)(i, &mut state) };
                    (state, age)
                },
            )
        },
        // SAFETY: No reference to either shared record survives into sleep.
        |soon| unsafe { (callbacks.sleep)(soon) },
    )
}

// SAFETY: Only the direct state and its age are passed.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_scanout_free(state: u32, age: u64) -> bool {
    scanout::free(state, age)
}

/// # Safety
/// Supply initialized immutable state for the call.
// SAFETY: The presentation lock prevents concurrent redraw updates.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_waits(again: &Again, state: u32, age: u64) -> bool {
    again.waits(state, age)
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The presentation lock serializes deferred redraw swaps.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_swap(again: &mut Again, surface: u32, own: u32) {
    again.swap(surface, own);
}

/// # Safety
/// Supply an initialized, exclusively borrowed state for the call.
// SAFETY: The presentation lock protects the pending swap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_scanout_end(again: &mut Again) -> u32 {
    again.end()
}
