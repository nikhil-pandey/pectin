//! Short-lived access to command-list storage before GPU submission.

use crate::job::pack::Commands;
use crate::job::render::ControlList;
#[cfg(test)]
use crate::job::render::Job;
#[cfg(test)]
use crate::job::texture::{Offsets, TextureBinding};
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

/// # Safety
/// The caller lends an exclusive, stationary job while recording a draw.
/// Keep the immutable binding, surface and BO metadata live during encoding,
/// and retain the BO contents through completion. As for encode, the indirect
/// list is exclusively writable and is not in use by the GPU.
// SAFETY: Private draw encoder entry point in mfv3d_job.c. Both outputs are
// byte offsets within the job's indirect control list.
#[cfg(test)]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_v3d_texture_state(
    raw: *mut Job,
    binding: *const TextureBinding,
) -> Offsets {
    // SAFETY: Draw bindings are immutable and disjoint from the mutable job.
    let (job, binding) = unsafe { (&mut *raw, &*binding) };
    // SAFETY: Each active binding retains the surface and its buffer.
    let surface = unsafe { &*binding.surface };
    // SAFETY: Read only the VA and register this BO for the lifetime of the job.
    let address = unsafe {
        super::render::add_buffer(job, surface.bo);
        (*surface.bo).offset.wrapping_add(surface.offset)
    };
    let mut offsets = Offsets::default();
    // SAFETY: The caller owns the indirect list and its mapping during the draw.
    job.failed |= !unsafe {
        encode(&mut job.indirect, |commands| {
            offsets = binding.emit(commands, surface, address);
        })
    };
    offsets
}
