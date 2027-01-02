//! Native event messages, recorder and IOSurface ownership. Commands are
//! private Rust storage. The adapter only lends the list and cursor.
use super::{List, Object, free};
use crate::objc;
use crate::recording::{Command, Progress, Resume};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Operation {
    object: Object,
    value: u64,
    kind: i32,
    encoder_kind: i32,
}

#[repr(C)]
#[derive(Default)]
struct Commands {
    commands: List<Operation>,
    current: usize,
}

#[repr(C)]
struct Pending {
    object: Object,
    value: u64,
}

const _: () = {
    assert!(size_of::<Commands>() == 32 && align_of::<Commands>() == 8);
    assert!(offset_of!(Commands, commands) == 0 && offset_of!(Commands, current) == 24);
    assert!(size_of::<Pending>() == 16 && align_of::<Pending>() == 8);
    assert!(offset_of!(Pending, object) == 0 && offset_of!(Pending, value) == 8);
    assert!(size_of::<Progress>() == 4 && Progress::Complete as u32 == 0);
    assert!(Progress::Barrier as u32 == 1 && Progress::Parked as u32 == 2);
    assert!(Progress::Signal as u32 == 3);
    assert!(Progress::Replay as u32 == 4 && Progress::Satisfied as u32 == 5);
    assert!(size_of::<Resume>() == 4 && Resume::Start as u32 == 0);
    assert!(Resume::AfterBarrier as u32 == 1 && Resume::AfterCommand as u32 == 2);
};

/// # Safety
/// Lend the private, zero-initialized or previously populated list before
/// commitment. Supply a retained or borrowed live recorder or event matching
/// the operation kind. Object messages cannot unwind or reenter the list.
// SAFETY: Unique recording.h entry, called by rv_cb_add_op.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_enqueue(
    list: &mut Commands,
    kind: i32,
    object: Object,
    value: u64,
    encoder_kind: i32,
) -> bool {
    list.commands.append(16, || Operation {
        // SAFETY: Take ownership only after reserving the command slot.
        object: unsafe { objc::retain(object) },
        value,
        kind,
        encoder_kind,
    })
}

impl Operation {
    fn command(&self) -> Command {
        match self.kind {
            2 => Command::Wait(self.value),
            3 => Command::Signal,
            _ => Command::Encoder {
                blit: self.encoder_kind == 0,
            },
        }
    }
}

impl Commands {
    fn take_current(&mut self) -> Option<Object> {
        if self.current >= self.commands.count {
            return None;
        }
        // SAFETY: The cursor selects an initialized slot in the exclusive
        // list. A released object pointer is only cleared, never dereferenced.
        let slot = unsafe { &mut *self.commands.items.add(self.current) };
        self.current += 1;
        Some(core::mem::replace(&mut slot.object, ptr::null_mut()))
    }
}

/// # Safety
/// The queue's sole runner holds the buffer and list through every step.
/// AfterBarrier follows a completed render barrier. Use AfterCommand only
/// after handling and releasing the current Replay, Signal or Satisfied
/// object. Parked leaves the reference in place for registration and retry
/// with Start. Supply a separate output and an atomic event reader that
/// never reenters Rust, retains the event or unwinds.
// SAFETY: Unique recording.h entry from the active queue's autorelease pool.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_run(
    list: &mut Commands,
    value: unsafe extern "C" fn(Object) -> u64,
    resume: Resume,
    pending: &mut MaybeUninit<Pending>,
) -> Progress {
    if matches!(resume, Resume::AfterCommand) && list.take_current().is_none() {
        return Progress::Complete;
    }
    let Some(op) = list.commands.items().get(list.current) else {
        return Progress::Complete;
    };
    let progress = op.command().progress(resume, || {
        // SAFETY: Only a retained wait event can request this acquire load.
        unsafe { value(op.object) }
    });
    if !matches!(progress, Progress::Barrier) {
        pending.write(Pending {
            object: op.object,
            value: op.value,
        });
    }
    progress
}

/// # Safety
/// Exclusively surrender this command buffer's pending list at teardown.
// SAFETY: Unique recording.h entry when destroying a command buffer.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_discard(list: *mut Commands) {
    // SAFETY: Detach before the first release can run an object's destructor.
    let mut owned = unsafe { list.replace(Commands::default()) };
    while let Some(pending) = owned.take_current() {
        // SAFETY: This slot transferred its reference to us exactly once.
        unsafe { objc::release(pending) };
    }
    // SAFETY: Only this detached list owns the libSystem allocation or null.
    unsafe { free(owned.commands.items.cast()) };
}

// The device already links these CoreFoundation and IOSurface primitives.
// An IOSurface use count protects the underlying storage independently of
// the CF object's reference count.
unsafe extern "C" {
    fn CFRetain(surface: Object) -> Object;
    fn CFRelease(surface: Object);
    fn IOSurfaceIncrementUseCount(surface: Object);
    fn IOSurfaceDecrementUseCount(surface: Object);
}

/// # Safety
/// Lend the private surface list and a live IOSurface or null.
// SAFETY: Unique recording.h entry during WindowServer encoding.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_hold(list: &mut List, surface: Object) -> bool {
    if surface.is_null() || list.items().contains(&surface) {
        return true;
    }
    list.append(8, || {
        // SAFETY: The originating texture or buffer owns the surface
        // until these calls have taken both forms of ownership.
        unsafe {
            CFRetain(surface);
            IOSurfaceIncrementUseCount(surface);
        }
        surface
    })
}

/// # Safety
/// Exclusively surrender the list once the GPU no longer uses the surfaces.
// SAFETY: Unique recording.h entry for completion and command buffer cleanup.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_release_held(list: *mut List) {
    // SAFETY: Detach first so the buffer owns no references during CFRelease.
    let owned = unsafe { list.replace(List::default()) };
    for &surface in owned.items() {
        // SAFETY: Exactly one use and retain per distinct live surface.
        unsafe {
            IOSurfaceDecrementUseCount(surface);
            CFRelease(surface);
        }
    }
    // SAFETY: The detached allocation or null belongs only to this list.
    unsafe { free(owned.items.cast()) };
}
