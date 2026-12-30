//! Metal owns every texture and performs all command-encoder messages after
//! validation. Only the native attachment reader runs during planning.
use super::Usage;
use crate::compiler::tile::{self, Attachment, Dispatch, Pass, Plan};
use crate::pass::Diagnostic;
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr;

#[repr(C)]
struct Start {
    error: *const c_char,
    width: u32,
    height: u32,
    count: u8,
    resume: [u8; 8],
}

const _: () = {
    assert!(size_of::<Start>() == 32 && align_of::<Start>() == 8);
    assert!(offset_of!(Start, error) == 0 && offset_of!(Start, width) == 8);
    assert!(offset_of!(Start, height) == 12 && offset_of!(Start, count) == 16);
    assert!(offset_of!(Start, resume) == 17);
    assert!(size_of::<Diagnostic>() == 192 && align_of::<Diagnostic>() == 1);
    assert!(offset_of!(Diagnostic, text) == 0);
};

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
/// Borrow the published pipeline usage and keep each attachment slot below
/// the supplied count live for synchronous reads. Supply separate, writable
/// plan and diagnostic storage. Only the selected output is initialized.
// SAFETY: Sole native/tile_pass.h planner. The native reader copies object
// fields without sending messages or changing the pipeline or attachments.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_cs_tile_plan(
    usage: &Usage,
    mask: u32,
    request: Dispatch,
    context: *const c_void,
    read: Read,
    output: *mut Plan,
    reason: *mut Diagnostic,
) -> bool {
    // SAFETY: Dispatch checks the attachment index and the 8-slot limit.
    let target = |index| unsafe { read(context, index) };
    let mut plan = Plan::default();
    if let Some(error) = request.plan(usage, mask, target, &mut plan) {
        // SAFETY: The adapter supplied writable storage for one diagnostic.
        unsafe { reason.write(error) };
        false
    } else {
        // SAFETY: The adapter supplied writable storage for the complete plan.
        unsafe { output.write(plan) };
        true
    }
}
