//! Short-lived access to command-list storage before GPU submission.

use crate::job::pack::Commands;
use crate::job::render::ControlList;
use core::mem::MaybeUninit;

/// # Safety
/// The caller exclusively owns this CL and the live CPU-mapped allocation
/// spanning [base, base + size). Previous GPU users must have retired.
/// The mapping must be disjoint from the descriptor itself, and remaining
/// CPU users must wait for this write before synchronizing and submitting.
pub(super) unsafe fn commands(list: &ControlList) -> Option<Commands<'_>> {
    let offset = list.offset();
    if list.base.is_null() || offset > list.size {
        return None;
    }
    // SAFETY: The allocation is writable for size bytes, excluding the CLE
    // prefetch pad. Use MaybeUninit because encoders only write new bytes.
    let bytes = unsafe {
        core::slice::from_raw_parts_mut(list.base.cast::<MaybeUninit<u8>>(), list.size as usize)
    };
    Some(Commands::new(bytes, offset))
}

/// # Safety
/// The exclusive mapping requirements of commands apply for the callback.
/// The caller also grants write access to the list cursor.
pub(super) unsafe fn encode(list: &mut ControlList, emit: impl FnOnce(&mut Commands<'_>)) -> bool {
    // SAFETY: The caller grants exclusive access through the end of emission.
    let Some(mut commands) = (unsafe { commands(list) }) else {
        return false;
    };
    emit(&mut commands);
    let (offset, failed) = (commands.offset, commands.failed);
    list.next = list.base.wrapping_add(offset);
    !failed
}
