//! Compute encoder decisions from graphics/metal/device.m at 5dd277d.
#![forbid(unsafe_code)]

use crate::{metallib, recording::Backing};

#[repr(C)]
pub(crate) struct Flush {
    pub(crate) handles: [u32; 47],
    pub(crate) count: u32,
    pub(crate) known: bool,
}

pub(crate) fn flush<T, B>(
    indirect: bool,
    textures: &[T; 16],
    buffers: &[B; 31],
    constants: &[usize; 31],
    texture: impl Fn(&T) -> Option<u32>,
    buffer: impl Fn(&B) -> Option<Backing>,
) -> Flush {
    let mut result = Flush {
        handles: [0; 47],
        count: 0,
        known: false,
    };
    if indirect {
        return result;
    }
    // Stop projecting objects at the first possible alias. Keep repeated
    // handles in binding order, even when two views have the same root.
    for handle in textures.iter().filter_map(texture) {
        if handle == 0 {
            return result;
        }
        result.handles[result.count as usize] = handle;
        result.count += 1;
    }
    for (object, &length) in buffers.iter().zip(constants) {
        if length != 0 {
            continue;
        }
        let Some(backing) = buffer(object) else {
            continue;
        };
        if backing.no_copy {
            return result;
        }
        if backing.handle != 0 {
            result.handles[result.count as usize] = backing.handle;
            result.count += 1;
        }
    }
    result.known = true;
    result
}

// An IOSurface may have multiple handles. A buffer-backed texture can
// alias a different binding. In either case leave the handle unread.
pub(crate) fn texture_handle(surface: bool, parent: bool, handle: impl FnOnce() -> u32) -> u32 {
    if surface || parent { 0 } else { handle() }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Size {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) depth: usize,
}

impl Size {
    fn axes(self) -> [usize; 3] {
        [self.width, self.height, self.depth]
    }

    pub(crate) fn grid(self, group: Self) -> Self {
        // NSUInteger addition wraps before division in the selector.
        let groups = |n: usize, d: usize| n.wrapping_add(d.max(1) - 1) / d.max(1);
        Self {
            width: groups(self.width, group.width),
            height: groups(self.height, group.height),
            depth: groups(self.depth, group.depth),
        }
    }
}

#[repr(C)]
pub(crate) struct Launch {
    pub(crate) groups: [u32; 3],
    pub(crate) group_size: [u32; 3],
    pub(crate) threads: [u32; 3],
    pub(crate) lengths: [u32; 31],
    pub(crate) image_width: u32,
    pub(crate) image_height: u32,
    pub(crate) over_limit: bool,
    pub(crate) nonempty: bool,
}

pub(crate) fn launch(
    grid: Size,
    group: Size,
    threads: Option<&Size>,
    limit: usize,
    lengths: &[usize; 31],
    image_width: usize,
    image_height: usize,
) -> Launch {
    let groups = grid.axes().map(|n| n as u32);
    // The pipeline limit applies to the original dimensions. Only the
    // submitted group uses one in place of a zero, before narrowing.
    let total = group
        .width
        .wrapping_mul(group.height)
        .wrapping_mul(group.depth);
    Launch {
        groups,
        group_size: group.axes().map(|n| n.max(1) as u32),
        threads: threads
            .copied()
            .unwrap_or_default()
            .axes()
            .map(|n| n as u32),
        lengths: lengths.map(|n| n.min(u32::MAX as usize) as u32),
        image_width: image_width as u32,
        image_height: image_height as u32,
        over_limit: total > limit,
        nonempty: !groups.contains(&0),
    }
}

#[repr(u8)]
pub(crate) enum Action {
    Skip,
    Stale,
    CheckSeed,
    WriteMirror,
    WriteGpu,
}

#[repr(C)]
pub(crate) struct Completion {
    pub(crate) actions: [Action; 16],
    pub(crate) clean_writes: bool,
}

pub(crate) fn complete(
    writes: u32,
    mirrors: u32,
    success: bool,
    window_server: bool,
) -> Completion {
    use Action::*;
    Completion {
        actions: core::array::from_fn(|slot| {
            let write = writes & (1 << slot) != 0;
            let mirror = mirrors & (1 << slot) != 0;
            match (success, write, mirror) {
                (false, true, _) if window_server => Stale,
                (true, false, false) if window_server => CheckSeed,
                (true, true, true) => WriteMirror,
                (true, true, false) => WriteGpu,
                _ => Skip,
            }
        }),
        clean_writes: success && window_server,
    }
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Builtin {
    pub(crate) addresses: [u32; 3],
    pub(crate) handles: [u32; 3],
    pub(crate) groups: u32,
    pub(crate) slot: u8,
    pub(crate) bytes: u8,
    pub(crate) saxpy: bool,
    pub(crate) run: bool,
}

pub(crate) fn builtin(
    name: &[u8],
    width: usize,
    buffer: impl Fn(usize) -> Option<Backing>,
    lengths: &[usize; 12],
    first_word: impl FnOnce(usize) -> u32,
) -> Builtin {
    let kernel = metallib::compute(name);
    let mut plan = Builtin::default();
    if !kernel.builtin {
        return plan;
    }
    let storage_count = if kernel.saxpy { 3 } else { 1 };
    for i in 0..storage_count {
        let Some(binding) = buffer(i).filter(|binding| binding.va != 0) else {
            return plan;
        };
        plan.addresses[i] = binding.va;
        plan.handles[i] = binding.handle;
    }
    plan.run = true;
    plan.saxpy = kernel.saxpy;
    plan.groups = width.max(1) as u32;
    // Fill can bind its constants in slot 1. SAXPY uses that slot as
    // input. Both prefer slot 3, then try slot 0 as the last choice.
    if let Some(slot) = [3, 1, 0]
        .into_iter()
        .find(|&i| lengths[i] >= 8 && !(i == 1 && kernel.saxpy))
    {
        plan.slot = slot as u8;
        plan.bytes = lengths[slot].min(16) as u8;
        let elements = first_word(slot);
        plan.groups = plan.groups.max(elements.wrapping_add(63) / 64);
    }
    plan
}
