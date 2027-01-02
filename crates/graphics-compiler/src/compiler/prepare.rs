//! Validate a Metal dispatch and construct the common variant key before
//! acquiring the compiler lock. The locked driver fills the per-box fields.
use super::dispatch::Outcome;
use super::variant::{Dispatch, KeyStatus};
use super::{BUFFERS, Dimensions, MAX_GROUP, MAX_MEMORY, Memory, MemoryStatus, Plan, Usage, plan};
use crate::pass::{Diagnostic, Texture, error};
use crate::texture::format::Format;
use crate::texture::{INLINE, Key, SLOTS, StageKey};
use core::mem::offset_of;

// The variant cache compares the complete record, including unused slots.
// Keep this padding-free layout in sync with variant_key in compiler_abi.c.
#[repr(C)]
#[derive(Default)]
pub(crate) struct VariantKey {
    pub(crate) raster_reads: u32,
    pub(crate) local: Dimensions,
    pub(crate) whole: Dimensions,
    pub(crate) bounded: u8,
    pub(crate) coarsened: u8,
    pub(crate) width: u16,
    pub(crate) height: u16,
    pub(crate) lengths: [u16; BUFFERS],
    pub(crate) formats: [u8; SLOTS],
    pub(crate) swizzles: [u32; SLOTS],
    pub(crate) samplers: [Key; SLOTS + INLINE],
}

const _: () = {
    assert!(
        size_of::<VariantKey>() == size_of::<super::pipeline::Key>()
            && align_of::<VariantKey>() == 4
    );
    assert!(offset_of!(VariantKey, raster_reads) == 0 && offset_of!(VariantKey, local) == 4);
    assert!(offset_of!(VariantKey, whole) == 16 && offset_of!(VariantKey, bounded) == 28);
    assert!(offset_of!(VariantKey, coarsened) == 29 && offset_of!(VariantKey, width) == 30);
    assert!(offset_of!(VariantKey, height) == 32 && offset_of!(VariantKey, lengths) == 34);
    assert!(offset_of!(VariantKey, formats) == 96 && offset_of!(VariantKey, swizzles) == 112);
    assert!(offset_of!(VariantKey, samplers) == 176);
};

pub(crate) enum FlushResult {
    Empty,
    Done,
    Missing(u32),
    Unsupported,
}

// Iterate only the original stores. Each successful replacement may
// emit more instructions, including additional memory writes.
pub(crate) fn flushes<T: Copy>(
    stores: Vec<T>,
    mut slot: impl FnMut(T) -> u32,
    format: impl Fn(u32) -> Option<&'static Format>,
    mut lower: impl FnMut(T, u32, &'static Format) -> bool,
) -> FlushResult {
    if stores.is_empty() {
        return FlushResult::Empty;
    }
    for store in stores {
        let target = slot(store);
        let Some(format) = format(target) else {
            return FlushResult::Missing(target);
        };
        if !lower(store, target, format) {
            return FlushResult::Unsupported;
        }
    }
    FlushResult::Done
}

impl VariantKey {
    #[cfg(native_variant_test)]
    pub(crate) fn fixture(local: Dimensions) -> Self {
        Self {
            local,
            whole: local,
            ..Self::default()
        }
    }

    pub(crate) fn select(&mut self, plan: &Plan, index: u32) {
        let region = plan.boxes[index as usize];
        self.local = region.local;
        self.bounded = region.bounded as u8;
        self.coarsened = region.coarsened as u8;
    }

    pub(crate) fn forbidden(&self, exact: u32, writes: u32) -> u32 {
        super::variant::forbidden(&self.formats, exact, writes, self.raster_reads)
    }

    pub(crate) fn placement(&self, shared: u32) -> super::Placement {
        super::place(shared, &self.lengths)
    }

    pub(crate) fn bind<'a>(
        &mut self,
        memory: Memory,
        stage: impl FnOnce(StageKey<'_>) -> KeyStatus,
        texture: impl FnOnce(usize) -> &'a Texture,
    ) -> Option<Diagnostic> {
        let Memory {
            status,
            width,
            height,
            total,
            slot,
            length,
            lengths,
        } = memory;
        match status {
            MemoryStatus::Ready => {}
            MemoryStatus::MissingTileSize => {
                return Some(error(format_args!(
                    "a tile function needs the tile size (imageblock_width/height)"
                )));
            }
            MemoryStatus::InvalidDimensions => {
                return Some(error(format_args!(
                    "invalid imageblock dimensions {width}x{height}"
                )));
            }
            MemoryStatus::MissingLength => {
                return Some(error(format_args!(
                    "threadgroup buffer {slot} has no length (setThreadgroupMemoryLength:atIndex:{slot})"
                )));
            }
            MemoryStatus::OverLimit => {
                return Some(error(format_args!(
                    "{total} bytes of threadgroup memory (threadgroup buffer {slot}: {length}) exceed the device's {MAX_MEMORY} (maxThreadgroupMemoryLength)"
                )));
            }
        }
        self.width = width as u16;
        self.height = height as u16;
        self.lengths = lengths;
        stage(StageKey {
            formats: &mut self.formats,
            swizzles: &mut self.swizzles,
            samplers: &mut self.samplers,
        })
        .finish(&mut self.raster_reads, texture)
    }
}

pub(crate) fn dispatch<'a>(
    ready: bool,
    group: impl Fn(usize) -> u32,
    describe: impl FnOnce() -> (&'a Usage, Dimensions, Option<Dimensions>),
    bind: impl FnOnce(Dispatch<'_>, &mut VariantKey) -> Option<Diagnostic>,
    submit: impl FnOnce(&Plan, &mut VariantKey) -> Outcome,
    diagnostic: &mut Diagnostic,
) -> bool {
    if !ready {
        *diagnostic = error(format_args!("not initialised"));
        return false;
    }
    let mut groups = [0; 3];
    for (axis, count) in groups.iter_mut().enumerate() {
        *count = group(axis);
        if *count == 0 {
            return true;
        }
    }
    let (usage, local, grid) = describe();
    let plan = plan(
        groups,
        local,
        grid,
        usage.retile_ok,
        usage.coarsen_ok,
        usage.has_barrier,
    );
    if plan.whole[0] == 0 {
        let [x, y, z] = local;
        let in_loop = if usage.bar_in_loop {
            ", barrier in a loop"
        } else {
            ""
        };
        let bad_if = if usage.bar_if_phi {
            ", barrier in an unsupported if"
        } else {
            ""
        };
        *diagnostic = error(format_args!(
            "threadgroup {x}x{y}x{z} exceeds {MAX_GROUP} threads and the kernel cannot be re-tiled or coarsened{in_loop}{bad_if}"
        ));
        return false;
    }

    let mut key = VariantKey {
        whole: plan.whole,
        ..VariantKey::default()
    };
    // Size the imageblock and estimate raster reads from the original Metal
    // dimensions, even when the plan has retiled the hardware workgroups.
    if let Some(reason) = bind(
        Dispatch {
            usage,
            groups: &groups,
            local: &local,
            grid: grid.as_ref(),
        },
        &mut key,
    ) {
        *diagnostic = reason;
        return false;
    }
    match submit(&plan, &mut key) {
        Outcome::Complete => true,
        Outcome::Failed => false,
        Outcome::NoVariant => {
            *diagnostic = error(format_args!("out of memory"));
            false
        }
    }
}
