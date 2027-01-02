//! Prepare the workgroup and shared memory for one compute shader variant.

use super::{Dimensions, MAX_GROUP, Usage, image_end};
use crate::coarsen_ffi::{Def, Emit};
use crate::pass::{BindingStatus, Diagnostic, Texture};
use crate::texture::{Key, SLOTS, Sampler, StageKey, format, tmu};
use core::mem::offset_of;

#[repr(C)]
#[derive(Default)]
pub(crate) struct KeyStatus {
    status: BindingStatus,
    slot: u8,
    expected: u8,
    level: u8,
    raster_reads: u32,
}

const _: () = {
    assert!(size_of::<KeyStatus>() == 8 && align_of::<KeyStatus>() == 4);
    assert!(offset_of!(KeyStatus, status) == 0 && offset_of!(KeyStatus, slot) == 1);
    assert!(offset_of!(KeyStatus, expected) == 2 && offset_of!(KeyStatus, level) == 3);
    assert!(offset_of!(KeyStatus, raster_reads) == 4);
};

impl KeyStatus {
    #[cfg(test)]
    pub(crate) fn fields(self) -> ([u8; 4], u32) {
        (
            [self.status as u8, self.slot, self.expected, self.level],
            self.raster_reads,
        )
    }

    pub(super) fn finish<'a>(
        self,
        raster_reads: &mut u32,
        texture: impl FnOnce(usize) -> &'a Texture,
    ) -> Option<Diagnostic> {
        if matches!(self.status, BindingStatus::Ready) {
            *raster_reads = self.raster_reads;
            return None;
        }
        Some(
            self.status
                .diagnostic(self.slot, self.expected, self.level, false, || {
                    texture(usize::from(self.slot))
                }),
        )
    }
}

pub(crate) struct Dispatch<'a> {
    pub usage: &'a Usage,
    pub groups: &'a Dimensions,
    pub local: &'a Dimensions,
    pub grid: Option<&'a Dimensions>,
}

impl StageKey<'_> {
    pub(crate) fn compute<'a>(
        self,
        dispatch: Dispatch<'_>,
        mut texture: impl FnMut(usize) -> Option<(&'a Texture, u8)>,
        mut sampler: impl FnMut(usize) -> Option<Sampler>,
        inline: impl Iterator<Item = Key>,
    ) -> KeyStatus {
        let usage = dispatch.usage;
        let used = usage.tex_read_mask | usage.tex_write_mask | usage.tex_query_mask;
        let mut result = KeyStatus::default();
        for slot in 0..SLOTS {
            let bit = 1 << slot;
            if used & bit == 0 {
                continue;
            }
            let Some((bound, dimension)) = texture(slot) else {
                result.status = BindingStatus::UnboundTexture;
                result.slot = slot as u8;
                return result;
            };
            let read = usage.tex_read_mask & bit != 0;
            let write = usage.tex_write_mask & bit != 0;
            let key = bound.key(dimension, false, read, write);
            if !matches!(key.status, BindingStatus::Ready) {
                result.status = key.status;
                result.slot = slot as u8;
                result.level = key.level;
                result.expected = key.expected;
                return result;
            }
            // Estimate copy cost with the caller's original dispatch dimensions,
            // before retiling or splitting the grid into partial workgroups.
            if read
                && !write
                && format::from_key(key.format).is_some_and(format::Format::is_rgba16f)
                && tmu::View::from(bound).raster(dispatch.groups, dispatch.local, dispatch.grid)
            {
                result.raster_reads |= bit;
            }
            self.formats[slot] = key.format;
            self.swizzles[slot] = key.swizzle;
        }
        for (slot, key) in self.samplers[..SLOTS].iter_mut().enumerate() {
            if usage.smp_mask & (1 << slot) == 0 {
                continue;
            }
            let Some(bound) = sampler(slot) else {
                result.status = BindingStatus::UnboundSampler;
                result.slot = slot as u8;
                return result;
            };
            *key = Key::bound(bound);
        }
        for (key, decoded) in self.samplers[SLOTS..].iter_mut().zip(inline) {
            *key = decoded;
        }
        result
    }
}

// Written and raster-read textures always use memory. Exact sampling also
// excludes formats that lose precision on the texture unit.
pub(crate) fn forbidden(formats: &[u8; SLOTS], exact: u32, writes: u32, raster: u32) -> u32 {
    let mut mask = writes | raster;
    for (slot, &key) in formats.iter().enumerate() {
        let bit = 1 << slot;
        if exact & bit != 0 && format::from_key(key).is_some_and(|f| f.inexact != 0) {
            mask |= bit;
        }
    }
    mask
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct Variant {
    pub(crate) local: Dimensions,
    pub(crate) whole: Dimensions,
    base: u32,
    pixel_bytes: u32,
    width: u16,
    height: u16,
    bounded: bool,
    coarsened: bool,
    flush: bool,
    buffers: bool,
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Stage {
    Partial,
    Image,
    Hoist,
    Guard,
    Coarsen,
    Workgroup,
    Flush,
    Place,
}

#[repr(C)]
pub(crate) struct Step {
    image_end: u32,
    physical: [u16; 3],
    pub(crate) stage: Stage,
}

const _: () = {
    assert!(size_of::<Variant>() == 40 && align_of::<Variant>() == 4);
    assert!(offset_of!(Variant, local) == 0 && offset_of!(Variant, whole) == 12);
    assert!(offset_of!(Variant, base) == 24 && offset_of!(Variant, pixel_bytes) == 28);
    assert!(offset_of!(Variant, width) == 32 && offset_of!(Variant, height) == 34);
    assert!(offset_of!(Variant, bounded) == 36 && offset_of!(Variant, coarsened) == 37);
    assert!(offset_of!(Variant, flush) == 38 && offset_of!(Variant, buffers) == 39);
    assert!(size_of::<Step>() == 12 && align_of::<Step>() == 4);
    assert!(offset_of!(Step, image_end) == 0 && offset_of!(Step, physical) == 4);
    assert!(offset_of!(Step, stage) == 10 && size_of::<Stage>() == 1);
};

impl Step {
    pub(crate) fn physical_size(&self) -> u32 {
        self.physical.into_iter().map(u32::from).product()
    }
}

impl Variant {
    #[cfg(test)]
    pub(super) fn unit() -> Self {
        Self {
            local: [1; 3],
            whole: [1; 3],
            ..Self::default()
        }
    }

    pub(crate) fn prepare(self, mut apply: impl FnMut(Step) -> bool) -> bool {
        let physical = if self.coarsened {
            [MAX_GROUP as u16, 1, 1]
        } else {
            self.local.map(|axis| axis as u16)
        };
        let image_end = image_end(
            self.base,
            self.width.into(),
            self.height.into(),
            self.pixel_bytes,
        );
        let image = self.pixel_bytes != 0 && self.width != 0 && self.height != 0;

        // Hoist before coarsening so collective copies stay outside virtual
        // rounds. Lower copies at the physical size and place argument buffers
        // last, after any shared mailbox created by hoisting.
        for (needed, stage) in [
            (self.local != self.whole, Stage::Partial),
            (image, Stage::Image),
            (self.flush && !self.bounded, Stage::Hoist),
            (self.bounded && !self.coarsened, Stage::Guard),
            (self.coarsened, Stage::Coarsen),
            (true, Stage::Workgroup),
            (self.flush, Stage::Flush),
            (self.buffers, Stage::Place),
        ] {
            if needed
                && !apply(Step {
                    image_end,
                    physical,
                    stage,
                })
            {
                return false;
            }
        }
        true
    }
}

pub(crate) enum Cleanup {
    Divergence,
    Hoist,
}

#[repr(u8)]
pub(crate) enum CleanupPass {
    LowerVarsToSsa,
    CopyPropagation,
    RemovePhis,
    ConstantFolding,
    DeadControlFlow,
    DeadCode,
    ConvertToLcssa,
    DivergenceAnalysis,
    RemoveDeadVariables,
    Algebraic,
}

impl Cleanup {
    pub(crate) fn run(self, mut apply: impl FnMut(CleanupPass) -> bool) {
        use CleanupPass::*;

        let divergence = matches!(self, Self::Divergence);
        if divergence {
            apply(LowerVarsToSsa);
        }
        // Run every pass in each round, even if an earlier pass made progress.
        loop {
            let mut progress = divergence && apply(CopyPropagation);
            progress |= apply(RemovePhis);
            progress |= apply(ConstantFolding);
            progress |= apply(DeadControlFlow);
            progress |= apply(DeadCode);
            if !progress {
                break;
            }
        }
        match self {
            Self::Divergence => {
                apply(ConvertToLcssa);
                apply(DivergenceAnalysis);
            }
            Self::Hoist => {
                // Expose uniform guards after nir_lower_goto_ifs.
                apply(RemoveDeadVariables);
            }
        }
    }
}

// Preserve the whole-group stride and index even in a partial group. The
// reported threads_per_threadgroup uses the same dimensions here. Apple GPUs
// instead use the partial group's own size for that value and the index.
pub(crate) fn partial_id<'a>(
    b: &Emit<'a>,
    local: Def<'a>,
    [x, y, z]: Dimensions,
    index: bool,
    bits: u32,
) -> Def<'a> {
    let id = if index {
        let row = b.add(
            b.mul_imm(b.channel(local, 2), y.into()),
            b.channel(local, 1),
        );
        b.add(b.mul_imm(row, x.into()), b.channel(local, 0))
    } else {
        let size = b.extent(x as i32, y as i32, z as i32);
        b.add(b.mul(b.group_id(), size), local)
    };
    b.convert(id, bits)
}

pub(crate) fn grid_guard<'a>(b: &Emit<'a>, id: Def<'a>, limit: Def<'a>) -> Def<'a> {
    let inside = |axis| b.unsigned_lt(b.channel(id, axis), b.channel(limit, axis));
    b.and(b.and(inside(0), inside(1)), inside(2))
}

// Only the two dimensions at the start of the imageblock parameter
// describe its size. The remaining words are padding.
pub(crate) fn imageblock_size(components: u32, bits: u32, offset: u64) -> bool {
    components == 2 && bits == 32 && offset == u64::from(crate::pass::params::CS_IB)
}

pub(crate) fn workgroup_size(render: bool, width: u32, components: u32, bits: u32) -> bool {
    !render && width != 0 && components == 3 && bits == 32
}

// The parameter table contains one 32-bit byte offset per dynamic buffer.
// Unrelated UBO reads stay as they are. An overlapping read must be entirely
// representable as consecutive slots or compilation fails.
pub(crate) fn offset_slots(
    offset: u64,
    components: u32,
) -> Result<Option<core::ops::Range<usize>>, ()> {
    let base = u64::from(crate::pass::params::CS_TG);
    let limit = base + 4 * super::BUFFERS as u64;
    let end = offset.wrapping_add(4 * u64::from(components));
    if end <= base || offset >= limit {
        Ok(None)
    } else if offset < base || !(offset - base).is_multiple_of(4) || end > limit {
        Err(())
    } else {
        let first = ((offset - base) / 4) as usize;
        Ok(Some(first..first + components as usize))
    }
}

// A full, 4-byte-aligned half2 or half4 can use a single 32- or 64-bit
// shared-memory transaction. Keep masked stores at their original width.
pub(crate) fn packed_words(
    components: u32,
    bits: u32,
    full_mask: bool,
    base: u32,
    alignment: u32,
    offset: u32,
) -> u32 {
    if bits == 16
        && matches!(components, 2 | 4)
        && full_mask
        && alignment >= 4
        && base.wrapping_add(offset).is_multiple_of(4)
    {
        components / 2
    } else {
        0
    }
}
