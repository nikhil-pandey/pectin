//! Metal owns every texture and performs all command-encoder messages after
//! validation. Only the native attachment reader runs during planning.
use super::metadata::Pipeline;
use crate::compiler::tile::{self, Attachment, Dispatch, Layout, Pass, Plan};
use crate::pass::Diagnostic;
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr;

#[repr(C)]
struct Descriptor {
    object: *const c_void,
    attachments: unsafe extern "C" fn(*const c_void) -> *const c_void,
    format: unsafe extern "C" fn(*const c_void, u32) -> usize,
}

#[repr(C)]
struct Start {
    error: *const c_char,
    width: u32,
    height: u32,
    count: u8,
    resume: [u8; 8],
}

const _: () = {
    assert!(size_of::<Descriptor>() == 24 && align_of::<Descriptor>() == 8);
    assert!(offset_of!(Descriptor, object) == 0 && offset_of!(Descriptor, attachments) == 8);
    assert!(offset_of!(Descriptor, format) == 16);
    assert!(size_of::<Start>() == 32 && align_of::<Start>() == 8);
    assert!(offset_of!(Start, error) == 0 && offset_of!(Start, width) == 8);
    assert!(offset_of!(Start, height) == 12 && offset_of!(Start, count) == 16);
    assert!(offset_of!(Start, resume) == 17);
    assert!(size_of::<Diagnostic>() == 192 && align_of::<Diagnostic>() == 1);
    assert!(offset_of!(Diagnostic, text) == 0);
};

/// # Safety
/// Lend the live compiled pipeline and either no descriptor for
/// compute, or a tile descriptor with synchronous non-throwing readers. Keep
/// its color attachments live during the scan. Supply disjoint writable
/// output and reason storage. Only the selected result is initialized.
// SAFETY: native/tile_pass.h declares this layout query. The two native
// readers send only descriptor messages and keep no Rust pointers.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_layout(
    pipeline: &Pipeline,
    descriptor: Option<&Descriptor>,
    output: *mut Layout,
    reason: *mut Diagnostic,
) -> bool {
    let mask = pipeline.info.tile_rt_mask();
    let pixel_bytes = pipeline.info.imageblock_pixel_bytes();
    let attachments = descriptor.map(|reader| {
        move || {
            // SAFETY: The native caller lends a live tile descriptor for this call.
            let colors = unsafe { (reader.attachments)(reader.object) };
            // SAFETY: Layout requests slots 0 through 7 on the borrowed list.
            // The reader accepts a nil list and reports zero for absent formats.
            move |index| unsafe { (reader.format)(colors, index) }
        }
    });
    let mut layout = Layout::default();
    if let Some(error) = layout.configure(&pipeline.usage, mask, pixel_bytes, attachments) {
        // SAFETY: The adapter supplied room for a NUL-terminated diagnostic.
        unsafe { reason.write(error) };
        false
    } else {
        // SAFETY: The native owner receives only copied scalar fields.
        unsafe { output.write(layout) };
        true
    }
}

/// # Safety
/// For a size query pass null. Otherwise lend the encoder's copied pass
/// properties for the duration of this call.
// SAFETY: Returned error strings are NUL-terminated static literals.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_tile_start(width: u32, height: u32, pass: Option<&Pass>) -> Start {
    let mut start = Start {
        error: ptr::null(),
        width: tile::dimension(width),
        height: tile::dimension(height),
        count: 0,
        resume: [0; 8],
    };
    if let Some(pass) = pass {
        if let Some(reason) = pass.rejection() {
            start.error = reason.as_ptr();
        } else {
            for index in pass.resume() {
                start.resume[start.count as usize] = index;
                start.count += 1;
            }
        }
    }
    start
}

type Read = unsafe extern "C" fn(*const c_void, u32) -> Attachment;

/// # Safety
/// Borrow the published pipeline and keep each attachment slot below
/// the supplied count live for synchronous reads. Supply separate, writable
/// plan and diagnostic storage. Only the selected output is initialized.
// SAFETY: Sole native/tile_pass.h planner. The native reader copies object
// fields without sending messages or changing the pipeline or attachments.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfcs_pipeline_tile_plan(
    pipeline: &Pipeline,
    request: Dispatch,
    context: *const c_void,
    read: Read,
    output: *mut Plan,
    reason: *mut Diagnostic,
) -> bool {
    // SAFETY: Dispatch checks the attachment index and the 8-slot limit.
    let target = |index| unsafe { read(context, index) };
    let mut plan = Plan::default();
    if let Some(error) = request.plan(
        &pipeline.usage,
        pipeline.info.tile_rt_mask(),
        target,
        &mut plan,
    ) {
        // SAFETY: The adapter supplied writable storage for one diagnostic.
        unsafe { reason.write(error) };
        false
    } else {
        // SAFETY: The adapter supplied writable storage for the complete plan.
        unsafe { output.write(plan) };
        true
    }
}
