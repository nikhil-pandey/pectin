//! Encoder arguments, resource tracking and replay from graphics/metal/device.m.
#![forbid(unsafe_code)]

pub(crate) mod mirrors;
pub(crate) mod render;

use crate::encoder::record;
use core::ffi::c_void;

// A heap's buffers share a handle. Mirrored and imported buffers can
// change outside that handle, so they need the full resource wait.
#[repr(C)]
pub(crate) struct Backing {
    pub(crate) handle: u32,
    pub(crate) va: u32,
    pub(crate) no_copy: bool,
    pub(crate) imported: bool,
    pub(crate) heap: bool,
}

impl Backing {
    fn direct(&self) -> bool {
        self.handle != 0 && self.va != 0
    }

    pub(crate) fn owned(&self) -> bool {
        self.direct() && !self.no_copy && !self.imported && !self.heap
    }

    pub(crate) fn track(&self, window_server: bool, mirrored: bool) -> bool {
        if self.direct() {
            // WindowServer also reads directly mapped vertices at submission.
            window_server && self.owned()
        } else {
            mirrored
        }
    }
}

// mfcs.h uses one binding layout for shader buffers, index buffers and
// the allocation identities in the indirect resource list.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Buffer {
    pub(crate) handle: u32,
    pub(crate) va: u32,
    pub(crate) offset: u32,
    pub(crate) size: u32,
    pub(crate) bytes: *const c_void,
    pub(crate) bytes_len: u32,
    pub(crate) attr_stride: u32,
    pub(crate) surface_id: u32,
    pub(crate) owned_bo: u8,
    pub(crate) contents: *const c_void,
}

#[repr(u32)]
pub(crate) enum Role {
    Standard,
    WindowVertex,
    WindowFragment,
    WindowIndex,
}

#[repr(C)]
pub(crate) struct Mapping {
    pub(crate) backing: Backing,
    pub(crate) handle: u32,
    pub(crate) va: u32,
    pub(crate) role: Role,
    pub(crate) offset: usize,
    pub(crate) length: usize,
    pub(crate) contents: *const c_void,
    pub(crate) surface: *mut c_void,
    pub(crate) window_server: bool,
    pub(crate) mirrored: bool,
}

impl Mapping {
    pub(crate) fn binding(&self, surface_id: impl FnOnce() -> u32) -> Buffer {
        let mut result = Buffer::allocation(&self.backing, self.handle, self.va);
        result.offset = self.offset as u32;
        if !matches!(self.role, Role::Standard) && !self.surface.is_null() {
            result.surface_id = surface_id();
        }
        // WindowServer leaves the index size at zero (rest of the BO).
        // Compare the original NSUInteger before narrowing the bound size.
        if !matches!(self.role, Role::WindowIndex) && self.offset < self.length {
            result.size = (self.length - self.offset) as u32;
            if matches!(self.role, Role::WindowFragment) && !self.contents.is_null() {
                result.contents = self.contents.wrapping_byte_add(self.offset);
            }
        }
        result
    }
}

#[repr(u32)]
pub(crate) enum Change {
    Offset,
    Stride,
}

impl Buffer {
    pub(crate) fn allocation(backing: &Backing, handle: u32, va: u32) -> Self {
        Self {
            handle,
            va,
            owned_bo: u8::from(backing.owned()),
            ..Self::default()
        }
    }

    pub(crate) fn inline(bytes: *const c_void, length: usize) -> Self {
        Self {
            bytes,
            bytes_len: length as u32,
            ..Self::default()
        }
    }

    pub(crate) fn change(&mut self, change: Change, value: usize) {
        match change {
            Change::Offset => {
                // The plain offset setter clears a dynamic stride even for
                // an unbound slot. The previous end is a 32-bit sum.
                self.attr_stride = 0;
                if self.handle != 0 {
                    let end = self.offset.wrapping_add(self.size);
                    self.offset = value as u32;
                    self.size = (end as usize).saturating_sub(value) as u32;
                }
            }
            Change::Stride => {
                self.attr_stride = if value == usize::MAX {
                    0 // MTLAttributeStrideStatic
                } else {
                    value.min(0xffff_fffe) as u32
                };
            }
        }
    }
}

#[repr(u32)]
pub(crate) enum Indirect {
    Dispatch,
    Draw,
    Indexed,
}

impl Indirect {
    // Check before the native wait. Nothing beyond the selected argument
    // record needs to be initialized or readable by the CPU.
    pub(crate) fn bytes(self, length: usize, offset: usize) -> usize {
        let words = match self {
            Self::Dispatch => 3,
            Self::Draw => 4,
            Self::Indexed => 5,
        };
        let bytes = words * size_of::<u32>();
        if offset.is_multiple_of(4) && record(length, offset, 0, 1, bytes).valid {
            bytes
        } else {
            0
        }
    }
}

#[repr(C)]
pub(crate) struct Arguments {
    pub(crate) words: [u32; 5],
}

#[repr(C)]
pub(crate) struct Grid {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) depth: u32,
    pub(crate) active: bool,
}

#[repr(C)]
pub(crate) struct Draw {
    pub(crate) start: usize,
    pub(crate) count: u32,
    pub(crate) instances: u32,
    pub(crate) base_vertex: i32,
    pub(crate) base_instance: u32,
}

impl Arguments {
    pub(crate) fn dispatch(self) -> Grid {
        let [width, height, depth, ..] = self.words;
        Grid {
            width,
            height,
            depth,
            active: width != 0 && height != 0 && depth != 0,
        }
    }

    pub(crate) fn draw(self, indexed: bool, index_type: usize, offset: usize) -> Draw {
        let [count, instances, start, fourth, fifth] = self.words;
        let start = start as usize;
        if indexed {
            // Metal supplies an index number and a signed base vertex.
            // The direct selector takes a byte offset with NSUInteger wrap.
            let stride = if index_type == 1 { 4 } else { 2 };
            Draw {
                start: offset.wrapping_add(start * stride),
                count,
                instances,
                base_vertex: fourth as i32,
                base_instance: fifth,
            }
        } else {
            Draw {
                start,
                count,
                instances,
                base_vertex: 0,
                base_instance: fourth,
            }
        }
    }
}

// NSInvocation numbers self and _cmd before the selector's arguments.
const FIRST: usize = 2;

struct Pointer {
    width: usize,
    count_index: usize,
    range: bool,
    objects: bool,
}

pub(crate) struct ArgumentCopy {
    pub(crate) bytes: usize,
    pub(crate) objects: usize,
}

pub(crate) enum Error {
    Unsupported,
    TooLarge,
}

pub(crate) fn copy(
    name: &[u8],
    index: usize,
    arguments: usize,
    count: impl FnOnce(usize, bool) -> usize,
) -> Result<ArgumentCopy, Error> {
    let pointer = pointer(name, index, arguments).ok_or(Error::Unsupported)?;
    let count = count(pointer.count_index, pointer.range);
    let bytes = count.checked_mul(pointer.width).ok_or(Error::TooLarge)?;
    Ok(ArgumentCopy {
        bytes,
        objects: if pointer.objects { count } else { 0 },
    })
}

fn pointer(name: &[u8], index: usize, arguments: usize) -> Option<Pointer> {
    // Only colon-terminated parts count, up to the original 16-part limit.
    let mut parts: [&[u8]; 16] = [&[]; 16];
    let mut count = 0;
    for part in name.split_inclusive(|&byte| byte == b':').take(parts.len()) {
        let Some(label) = part.strip_suffix(b":") else {
            break;
        };
        parts[count] = label;
        count += 1;
    }
    if arguments != count + FIRST {
        return None;
    }
    let parts = &parts[..count];
    let position = index.checked_sub(FIRST)?;
    let label = parts.get(position)?;
    let objects = [
        &b"Buffers"[..],
        b"Textures",
        b"SamplerStates",
        b"Resources",
        b"resources",
        b"Heaps",
        b"heaps",
    ]
    .iter()
    .any(|suffix| label.ends_with(suffix));

    // Byte copies name their length immediately after the pointer. Arrays
    // use whichever count or range appears first in the whole selector.
    let (width, source) = if label.ends_with(b"Bytes") || label.ends_with(b"bytes") {
        let next = position + 1;
        if *parts.get(next)? != b"length" {
            return None;
        }
        (1, next)
    } else {
        let width = if objects || label.ends_with(b"offsets") || label.ends_with(b"Strides") {
            size_of::<usize>()
        } else if label.ends_with(b"Clamps") {
            size_of::<f32>()
        } else if label.ends_with(b"Viewports") {
            size_of::<[f64; 6]>()
        } else if label.ends_with(b"ScissorRects") {
            size_of::<[usize; 4]>()
        } else {
            return None;
        };
        let source = parts
            .iter()
            .position(|&part| matches!(part, b"count" | b"withRange"))?;
        (width, source)
    };
    Some(Pointer {
        width,
        count_index: source + FIRST,
        range: parts[source] == b"withRange",
        objects,
    })
}

// One batch ends before the next reset. A caller invokes its messages only
// after returning from Rust, since an encoder may itself use Rust operations.
#[repr(C)]
pub(crate) struct Cursor {
    pub(crate) call: usize,
    pub(crate) segment: usize,
}

impl Cursor {
    pub(crate) fn batch(
        &mut self,
        calls: usize,
        segments: &[usize],
        render: bool,
    ) -> Option<(core::ops::Range<usize>, usize)> {
        if self.call >= calls {
            return None;
        }
        // Empty sub-encoders can share a start. Count every nonzero reset
        // before a call, including the first tail store action. No reset
        // is emitted for an empty suffix without a following call.
        let mut resets = 0;
        while let Some(&start) = segments.get(self.segment) {
            if start > self.call {
                break;
            }
            if render && start != 0 {
                resets += 1;
            }
            self.segment += 1;
        }
        let start = self.call;
        self.call = segments
            .get(self.segment)
            .copied()
            .unwrap_or(calls)
            .min(calls);
        Some((start..self.call, resets))
    }
}

pub(crate) enum Command {
    Wait(u64),
    Signal,
    Encoder { blit: bool },
}

#[repr(u32)]
pub(crate) enum Progress {
    Complete,
    Barrier,
    Parked,
    Signal,
    Replay,
    Satisfied,
}

#[repr(u32)]
pub(crate) enum Resume {
    Start,
    AfterBarrier,
    AfterCommand,
}

impl Command {
    // A barrier belongs only to this attempt. A parked wait resumes with
    // Start at the same position and must finish a fresh barrier.
    pub(crate) fn progress(self, resume: Resume, value: impl FnOnce() -> u64) -> Progress {
        if !matches!(resume, Resume::AfterBarrier) && !matches!(self, Self::Encoder { blit: false })
        {
            return Progress::Barrier;
        }
        match self {
            Self::Wait(target) if value() < target => Progress::Parked,
            Self::Wait(_) => Progress::Satisfied,
            Self::Signal => Progress::Signal,
            Self::Encoder { .. } => Progress::Replay,
        }
    }
}

// An encoder can run immediately until its buffer has to wait for
// another command buffer or for an event. Queues with limited slots
// always start their buffers in deferred mode.
#[repr(u32)]
pub(crate) enum Request {
    Encode,
    Force,
    Wait,
    Signal,
}

#[repr(C)]
pub(crate) struct Admission {
    current: u64,
    target: u64,
    status: usize,
    signals: i32,
    request: Request,
    window_server: bool,
    recording: bool,
    has_queue: bool,
}

#[repr(u32)]
pub(crate) enum Disposition {
    Inspect,
    Immediate,
    Record,
    Hold,
    Ignore,
}

#[repr(C)]
pub(crate) struct Choice {
    disposition: Disposition,
    begin: bool,
    unreached: bool,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Request>() == 4 && Request::Encode as u32 == 0);
    assert!(Request::Force as u32 == 1 && Request::Wait as u32 == 2 && Request::Signal as u32 == 3);
    assert!(size_of::<Admission>() == 40 && align_of::<Admission>() == 8);
    assert!(offset_of!(Admission, current) == 0 && offset_of!(Admission, target) == 8);
    assert!(offset_of!(Admission, status) == 16 && offset_of!(Admission, signals) == 24);
    assert!(offset_of!(Admission, request) == 28 && offset_of!(Admission, window_server) == 32);
    assert!(offset_of!(Admission, recording) == 33 && offset_of!(Admission, has_queue) == 34);
    assert!(size_of::<Disposition>() == 4 && Disposition::Inspect as u32 == 0);
    assert!(Disposition::Immediate as u32 == 1 && Disposition::Record as u32 == 2);
    assert!(Disposition::Hold as u32 == 3 && Disposition::Ignore as u32 == 4);
    assert!(size_of::<Choice>() == 8 && align_of::<Choice>() == 4);
    assert!(offset_of!(Choice, disposition) == 0 && offset_of!(Choice, begin) == 4);
    assert!(offset_of!(Choice, unreached) == 5);
};

impl Admission {
    pub(crate) fn decide(self, first: Option<bool>) -> Choice {
        const COMMITTED: usize = 2;
        const SIGNAL_SLOTS: i32 = 16;
        let unreached = matches!(self.request, Request::Wait) && self.current < self.target;
        let forced = matches!(self.request, Request::Force);
        let can_record = forced
            || (!self.window_server
                && (matches!(self.request, Request::Encode) || self.status < COMMITTED));

        let mut begin = false;
        if can_record && !self.recording && self.has_queue {
            // Only ordinary encoding and reached waits or signals need a
            // queue snapshot. An unreached wait forces recording on its own.
            begin = if forced || unreached {
                true
            } else if let Some(first) = first {
                !first
            } else {
                return Choice {
                    disposition: Disposition::Inspect,
                    begin: false,
                    unreached,
                };
            };
        }
        let disposition = if can_record && (self.recording || begin) {
            Disposition::Record
        } else {
            match self.request {
                Request::Wait if !unreached => Disposition::Ignore,
                Request::Signal if self.status < COMMITTED && self.signals < SIGNAL_SLOTS => {
                    Disposition::Hold
                }
                _ => Disposition::Immediate,
            }
        };
        Choice {
            disposition,
            begin,
            unreached,
        }
    }
}

// Each transition runs under the native queue lock. A notification can
// arrive after an empty scan or during listener registration. A separate
// Stalled transition consumes that kick before giving up the runner.
#[repr(C)]
pub(crate) struct Scheduler {
    running: bool,
    kick: bool,
    posted: bool,
}

#[repr(u32)]
pub(crate) enum Event {
    Request,
    Run,
    Scan,
    Stalled,
}

#[repr(u32)]
pub(crate) enum Action {
    Idle,
    Post,
    Start,
    Inspect,
    Retry,
    Stop,
}

const _: () = {
    assert!(size_of::<Scheduler>() == 3 && align_of::<Scheduler>() == 1);
    assert!(core::mem::offset_of!(Scheduler, running) == 0);
    assert!(core::mem::offset_of!(Scheduler, kick) == 1);
    assert!(core::mem::offset_of!(Scheduler, posted) == 2);
    assert!(Event::Request as u32 == 0 && Event::Run as u32 == 1);
    assert!(Event::Scan as u32 == 2 && Event::Stalled as u32 == 3);
    assert!(Action::Idle as u32 == 0 && Action::Post as u32 == 1);
    assert!(Action::Start as u32 == 2 && Action::Inspect as u32 == 3);
    assert!(Action::Retry as u32 == 4 && Action::Stop as u32 == 5);
};

impl Scheduler {
    pub(crate) fn step(&mut self, event: Event, asynchronous: bool) -> Action {
        match event {
            Event::Request if asynchronous && !self.running && !self.posted => {
                self.posted = true;
                Action::Post
            }
            Event::Request if asynchronous => {
                self.kick = true;
                Action::Idle
            }
            Event::Request | Event::Run => {
                if self.running {
                    self.kick = true;
                    return Action::Idle;
                }
                self.posted = false;
                self.running = true;
                Action::Start
            }
            Event::Scan => {
                self.kick = false;
                Action::Inspect
            }
            Event::Stalled if self.kick => Action::Retry,
            Event::Stalled => {
                self.running = false;
                Action::Stop
            }
        }
    }
}
