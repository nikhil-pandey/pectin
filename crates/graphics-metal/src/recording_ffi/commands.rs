//! Native event messages, recorder and IOSurface ownership. Commands are
//! private Rust storage. The adapter only lends the list and cursor.
use super::{List, Object, Ops, free, replay};
use crate::recording::{self, Command, Progress, Runner};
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
struct Wait {
    event: Object,
    value: u64,
}

#[repr(C)]
struct Messages<'a> {
    recording: &'a Ops,
    value: unsafe extern "C" fn(Object) -> u64,
    signal: unsafe extern "C" fn(Object, u64),
    now: unsafe extern "C" fn() -> f64,
    create: unsafe extern "C" fn(Object, Object) -> Object,
    end: unsafe extern "C" fn(Object),
}

const _: () = {
    assert!(size_of::<Commands>() == 32 && align_of::<Commands>() == 8);
    assert!(offset_of!(Commands, commands) == 0 && offset_of!(Commands, current) == 24);
    assert!(size_of::<Wait>() == 16 && align_of::<Wait>() == 8);
    assert!(offset_of!(Wait, event) == 0 && offset_of!(Wait, value) == 8);
    assert!(size_of::<Messages>() == 48 && align_of::<Messages>() == 8);
    assert!(offset_of!(Messages, recording) == 0 && offset_of!(Messages, value) == 8);
    assert!(offset_of!(Messages, signal) == 16 && offset_of!(Messages, now) == 24);
    assert!(offset_of!(Messages, create) == 32 && offset_of!(Messages, end) == 40);
    assert!(size_of::<Progress>() == 4 && Progress::Complete as u32 == 0);
    assert!(Progress::Barrier as u32 == 1 && Progress::Parked as u32 == 2);
};

/// # Safety
/// Lend the private, zero-initialized or previously populated list before
/// commitment. Supply a retained or borrowed live recorder or event matching
/// the operation kind. Object messages cannot unwind or reenter the list.
// SAFETY: Unique recording.h entry, called by rv_cb_add_op.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_enqueue(
    list: &mut Commands,
    ops: &Ops,
    kind: i32,
    object: Object,
    value: u64,
    encoder_kind: i32,
) -> bool {
    list.commands.append(16, || Operation {
        // SAFETY: Take ownership only after reserving the command slot.
        object: unsafe { (ops.retain)(object) },
        value,
        kind,
        encoder_kind,
    })
}

struct Execution<'a> {
    list: &'a mut Commands,
    ops: &'a Messages<'a>,
    buffer: Object,
    start: *mut f64,
}

impl Execution<'_> {
    fn object(&self) -> Object {
        self.list.commands.items()[self.list.current].object
    }
}

impl Runner for Execution<'_> {
    fn current(&self) -> Option<Command> {
        let op = self.list.commands.items().get(self.list.current)?;
        Some(match op.kind {
            2 => Command::Wait(op.value),
            3 => Command::Signal(op.value),
            _ => Command::Encoder {
                blit: op.encoder_kind == 0,
            },
        })
    }

    fn event_value(&self) -> u64 {
        // SAFETY: The pending wait owns this event until advance.
        unsafe { (self.ops.value)(self.object()) }
    }

    fn signal(&self, value: u64) {
        // SAFETY: The pending signal owns this event through the update.
        unsafe { (self.ops.signal)(self.object(), value) }
    }

    fn replay(&self) {
        let recorder = self.object();
        // SAFETY: The command holds the immutable recorder and a live
        // command buffer through creation, invocation and endEncoding.
        unsafe {
            let before = (self.ops.now)();
            let encoder = (self.ops.create)(recorder, self.buffer);
            if !encoder.is_null() {
                let child = (self.ops.recording.child)(recorder);
                let render = self.list.commands.items()[self.list.current].encoder_kind == 2;
                replay(&*child.recording, self.ops.recording, encoder, render);
                (self.ops.end)(encoder);
                (self.ops.recording.release)(encoder);
            }
            // Encoding can establish an earlier time. Inspect the native
            // field after replay and never hold a borrow across messages.
            if self.start.read() == 0.0 {
                self.start.write(before);
            }
        }
    }

    fn advance(&mut self) {
        // SAFETY: Release this command exactly once after it runs. The
        // list stays stationary until the single runner has returned.
        unsafe {
            (self.ops.recording.release)(self.object());
            (*self.list.commands.items.add(self.list.current)).object = ptr::null_mut();
        }
        self.list.current += 1;
    }
}

/// # Safety
/// The queue's single runner owns the committed list. Retain the queue,
/// buffer and live GPU start field throughout execution. Native messages
/// cannot unwind or reenter the runner. After a barrier, finish the current
/// render ticket before resuming with `finished_pass = true`. Supply a separate
/// wait slot. Only Parked initializes it. Register the listener before the
/// pending event can be released. Resume with `finished_pass = false` so
/// the same wait requests a fresh barrier.
// SAFETY: Unique recording.h entry from the active queue's autorelease pool.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_run(
    list: &mut Commands,
    ops: &Messages<'_>,
    buffer: Object,
    start: *mut f64,
    finished_pass: bool,
    wait: &mut MaybeUninit<Wait>,
) -> Progress {
    let mut execution = Execution {
        list,
        ops,
        buffer,
        start,
    };
    let progress = recording::run(&mut execution, finished_pass);
    if matches!(progress, Progress::Parked) {
        // A parked wait stays at the cursor and retains its event. The native
        // registration may wake the queue synchronously if allocation fails.
        let op = &execution.list.commands.items()[execution.list.current];
        wait.write(Wait {
            event: op.object,
            value: op.value,
        });
    }
    progress
}

/// # Safety
/// Surrender the private list after execution or abandonment. The release
/// message must return synchronously without unwinding or reentry.
// SAFETY: Unique recording.h entry when destroying the command buffer.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_discard(list: &mut Commands, ops: &Ops) {
    let owned = core::mem::take(list);
    for op in &owned.commands.items()[owned.current..] {
        // SAFETY: Pending operations own exactly one object reference each.
        unsafe { (ops.release)(op.object) };
    }
    // SAFETY: Only this list owns the libSystem allocation or null.
    unsafe { free(owned.commands.items.cast()) };
}

/// # Safety
/// Lend the private surface list and a live IOSurface or null. Supply
/// CFRetain and IOSurfaceIncrementUseCount from the device's frameworks.
// SAFETY: Unique recording.h entry during WindowServer encoding.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_hold(
    list: &mut List,
    surface: Object,
    retain: unsafe extern "C" fn(Object) -> Object,
    increment: unsafe extern "C" fn(Object),
) -> bool {
    if surface.is_null() || list.items().contains(&surface) {
        return true;
    }
    list.append(8, || {
        // SAFETY: The originating texture or buffer owns the surface
        // until these calls have taken both forms of ownership.
        unsafe {
            retain(surface);
            increment(surface);
        }
        surface
    })
}

/// # Safety
/// Exclusively surrender the list once the GPU no longer uses the surfaces.
/// Supply IOSurfaceDecrementUseCount and CFRelease for those same surfaces.
// SAFETY: Unique recording.h entry for completion and command buffer cleanup.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_release_held(
    list: &mut List,
    decrement: unsafe extern "C" fn(Object),
    release: unsafe extern "C" fn(Object),
) {
    let owned = core::mem::take(list);
    for &surface in owned.items() {
        // SAFETY: Exactly one use and retain per distinct live surface.
        unsafe {
            decrement(surface);
            release(surface);
        }
    }
    // SAFETY: The detached allocation or null belongs only to this list.
    unsafe { free(owned.items.cast()) };
}
