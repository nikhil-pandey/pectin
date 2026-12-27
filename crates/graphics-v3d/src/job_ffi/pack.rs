//! Short-lived access to command-list storage before GPU submission.

use crate::job::pack::Commands;
use crate::job::render::ControlList;
use core::mem::MaybeUninit;

/// # Safety
/// The caller exclusively owns this CL and the live CPU-mapped allocation
/// spanning [base, base + size). Previous GPU users must have retired.
/// The mapping must be disjoint from the descriptor itself, and remaining
/// CPU users must wait for this write before synchronizing and submitting.
pub(super) unsafe fn encode(list: &mut ControlList, emit: impl FnOnce(&mut Commands<'_>)) -> bool {
    let offset = list.offset();
    if list.base.is_null() || offset > list.size {
        return false;
    }
    // SAFETY: The allocation is writable for size bytes, excluding the CLE
    // prefetch pad. Use MaybeUninit because encoders only write new bytes.
    let bytes = unsafe {
        core::slice::from_raw_parts_mut(list.base.cast::<MaybeUninit<u8>>(), list.size as usize)
    };
    let mut commands = Commands::new(bytes, offset);
    emit(&mut commands);
    list.next = list.base.wrapping_add(commands.offset);
    !commands.failed
}
