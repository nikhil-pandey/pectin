//! Workgroup selection and adaptive dispatch slicing for Metal compute pipelines.
#![forbid(unsafe_code)]

pub(crate) mod dispatch;
pub(crate) mod pipeline;
pub(crate) mod prepare;
pub(crate) mod tile;
pub(crate) mod variant;

use core::array::from_fn;
use core::mem::offset_of;

const MAX_GROUP: u32 = 256;
const MAX_COARSENED_GROUP: u32 = 1024;
const SLICE_US: f32 = 20_000.0;
const SAFE_US: f32 = 200_000.0;
const UNEVEN_THREADS: u64 = 256 * 1024;
const MAX_AXIS: u32 = 65_535;

type Dimensions = [u32; 3];

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct WorkgroupBox {
    first: Dimensions,
    groups: Dimensions,
    local: Dimensions,
    bounded: u32,
    coarsened: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Plan {
    pub(crate) whole: Dimensions,
    pub(crate) groups: Dimensions,
    pub(crate) grid: Dimensions,
    pub(crate) count: u32,
    pub(crate) boxes: [WorkgroupBox; 8],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Slice {
    pub(crate) base: Dimensions,
    pub(crate) groups: Dimensions,
    pub(crate) not_first: u32,
    pub(crate) not_last: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct RunResult {
    pub(crate) us: u64,
    pub(crate) slices: u32,
    pub(crate) us_per_wg: f32,
    pub(crate) peak_us: f32,
    pub(crate) ok: u32,
}

// Keep both sides in sync with graphics/compiler/mfcs_dispatch.h.
const _: () = {
    assert!(size_of::<WorkgroupBox>() == 44 && align_of::<WorkgroupBox>() == 4);
    assert!(offset_of!(WorkgroupBox, first) == 0 && offset_of!(WorkgroupBox, groups) == 12);
    assert!(offset_of!(WorkgroupBox, local) == 24 && offset_of!(WorkgroupBox, bounded) == 36);
    assert!(offset_of!(WorkgroupBox, coarsened) == 40);
    assert!(size_of::<Plan>() == 392 && align_of::<Plan>() == 4);
    assert!(offset_of!(Plan, whole) == 0 && offset_of!(Plan, groups) == 12);
    assert!(offset_of!(Plan, grid) == 24 && offset_of!(Plan, count) == 36);
    assert!(offset_of!(Plan, boxes) == 40);
    assert!(size_of::<Slice>() == 32 && align_of::<Slice>() == 4);
    assert!(offset_of!(Slice, base) == 0 && offset_of!(Slice, groups) == 12);
    assert!(offset_of!(Slice, not_first) == 24 && offset_of!(Slice, not_last) == 28);
    assert!(size_of::<RunResult>() == 24 && align_of::<RunResult>() == 8);
    assert!(offset_of!(RunResult, us) == 0 && offset_of!(RunResult, slices) == 8);
    assert!(offset_of!(RunResult, us_per_wg) == 12 && offset_of!(RunResult, peak_us) == 16);
    assert!(offset_of!(RunResult, ok) == 20);
};

fn group_size([x, y, z]: Dimensions) -> u32 {
    x.wrapping_mul(y).wrapping_mul(z)
}

fn volume([x, y, z]: Dimensions) -> u64 {
    (u64::from(x) * u64::from(y)).wrapping_mul(u64::from(z))
}

fn choose_local(threads: Dimensions, retile: bool, coarsen: bool) -> Option<Dimensions> {
    let size = group_size(threads);
    if threads.contains(&0) {
        return None;
    }
    if size <= MAX_GROUP {
        return Some(threads);
    }
    if retile {
        let mut budget = MAX_GROUP;
        return Some(threads.map(|axis| {
            let mut best = 1;
            for divisor in 1..=axis.min(budget) {
                if axis.is_multiple_of(divisor) {
                    best = divisor;
                }
            }
            budget /= best;
            best
        }));
    }
    (coarsen && size <= MAX_COARSENED_GROUP).then_some(threads)
}

pub fn plan(
    groups: Dimensions,
    threads: Dimensions,
    grid: Option<Dimensions>,
    retile: bool,
    coarsen: bool,
    has_barrier: bool,
) -> Plan {
    let Some(whole) = choose_local(threads, retile, coarsen) else {
        return Plan::default();
    };
    let coarsened = group_size(whole) > MAX_GROUP;
    let mut plan = Plan {
        whole,
        groups: from_fn(|i| groups[i].wrapping_mul(threads[i] / whole[i])),
        grid: grid.unwrap_or_else(|| from_fn(|i| groups[i].wrapping_mul(threads[i]))),
        ..Plan::default()
    };
    let remainder: Dimensions = from_fn(|i| plan.grid[i] % whole[i]);
    if grid.is_none() || !(has_barrier || coarsened) || remainder == [0; 3] {
        plan.boxes[0] = WorkgroupBox {
            groups: plan.groups,
            local: whole,
            bounded: grid.is_some().into(),
            coarsened: coarsened.into(),
            ..WorkgroupBox::default()
        };
        plan.count = 1;
        return plan;
    }

    // A guard could leave an entire 16-lane hardware thread outside a barrier.
    // Coarsened groups also run every invocation. Compile partial groups at
    // their true sizes, with bit i selecting the final group along axis i.
    let full: Dimensions = from_fn(|i| plan.grid[i] / whole[i]);
    for mask in 0..8 {
        let mut region = WorkgroupBox {
            groups: full,
            local: whole,
            ..WorkgroupBox::default()
        };
        for i in 0..3 {
            if mask & (1 << i) != 0 {
                region.first[i] = full[i];
                region.groups[i] = 1;
                region.local[i] = remainder[i];
            }
        }
        if region.groups.contains(&0) || region.local.contains(&0) {
            continue;
        }
        region.coarsened = (group_size(region.local) > MAX_GROUP).into();
        plan.boxes[plan.count as usize] = region;
        plan.count += 1;
    }
    plan
}

impl RunResult {
    fn budget(&self, all: u64, last: u64, uneven: bool, threads: u64) -> u64 {
        let mut want = if self.us_per_wg > 0.0 {
            (SLICE_US / self.us_per_wg) as u64
        } else if all <= 4 {
            all
        } else {
            all.wrapping_add(63) / 64
        };
        if last != 0 {
            want = want.min(last * 8);
        }
        // Bound data-dependent loops using the peak cost. Past slices can be
        // much cheaper than the next one and the GPU watchdog fires at 500 ms.
        if uneven {
            if threads >= UNEVEN_THREADS {
                want = want.min(if last == 0 {
                    all.wrapping_add(63) / 64
                } else {
                    all.wrapping_add(7) / 8
                });
            }
            if self.peak_us > 0.0 {
                want = want.min((SAFE_US / self.peak_us) as u64);
            }
        }
        want.clamp(1, 1 << 22)
    }
}

impl WorkgroupBox {
    // A slice is contiguous in x-major order and can span rows or layers
    // only when it starts at the corresponding boundary.
    fn slice(&self, done: u64, all: u64, want: u64) -> Slice {
        let [nx, ny, nz] = self.groups;
        let rows = done / u64::from(nx);
        let x = (done % u64::from(nx)) as u32;
        let y = (rows % u64::from(ny)) as u32;
        let z = (rows / u64::from(ny)) as u32;
        let groups = if x != 0 || want < u64::from(nx) || nx > MAX_AXIS {
            [(nx - x).min(want as u32).min(MAX_AXIS), 1, 1]
        } else if y != 0 || want < u64::from(nx) * u64::from(ny) || ny > MAX_AXIS {
            [nx, (ny - y).min(want as u32 / nx).min(MAX_AXIS), 1]
        } else {
            [nx, ny, (nz - z).min(want as u32 / nx / ny).min(MAX_AXIS)]
        };
        Slice {
            base: from_fn(|i| self.first[i].wrapping_add([x, y, z][i])),
            groups,
            not_first: (done != 0).into(),
            not_last: (done.wrapping_add(volume(groups)) < all).into(),
        }
    }
}

// Match Clang's default contraction on Apple targets. A one-bit change in
// the estimate can change the number of groups in the next submission.
pub(crate) fn decay(previous: f32, top: f32) -> f32 {
    #[cfg(target_arch = "aarch64")]
    {
        (top - previous).mul_add(0.1, previous)
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        previous + (top - previous) * 0.1
    }
}

pub fn run(
    region: WorkgroupBox,
    physical: Dimensions,
    uneven: bool,
    us_per_wg: f32,
    peak_us: f32,
    mut submit: impl FnMut(Slice) -> Option<u64>,
    decay: impl FnOnce(f32, f32) -> f32,
) -> RunResult {
    let mut result = RunResult {
        us_per_wg,
        peak_us,
        ..RunResult::default()
    };
    let all = volume(region.groups);
    let threads = all.wrapping_mul(volume(physical));
    let mut done = 0;
    let mut last = 0;
    let mut top = 0.0_f32;
    while done < all {
        let want = result.budget(all, last, uneven, threads);
        let slice = region.slice(done, all, want);
        result.slices = result.slices.wrapping_add(1);
        let Some(us) = submit(slice) else {
            result.us_per_wg = if result.us_per_wg > 0.0 {
                result.us_per_wg * 8.0
            } else {
                SLICE_US
            };
            return result;
        };
        last = volume(slice.groups);
        done = done.wrapping_add(last);
        result.us = result.us.wrapping_add(us);

        // Submitting takes about 80 microseconds. Raise the estimate now and
        // lower it only after the entire box completes.
        let per = us.saturating_sub(80).max(1) as f32 / last as f32;
        result.us_per_wg = result.us_per_wg.max(per);
        result.peak_us = result.peak_us.max(per);
        top = top.max(per);
    }
    if top < result.us_per_wg {
        result.us_per_wg = decay(result.us_per_wg, top);
    }
    result.ok = 1;
    result
}

// One dispatch shares its bindings across all workgroup boxes. A failed
// binding can still leave pinned shadows and either allocation to release.
pub(crate) struct Submission {
    pub ready: bool,
    pub boxes: u32,
    pub shadows: u32,
    pub writes: u32,
    pub log_textures: Option<u32>,
}

#[repr(u8)]
pub(crate) enum SubmitStep {
    Begin,
    Record,
    ReleaseShadow,
    FreeBuffers,
    Invalidate,
    LogDispatch,
    LogTexture,
    LogError,
}

impl Submission {
    pub(crate) fn finish(
        self,
        mut run_box: impl FnMut(u32) -> RunResult,
        mut apply: impl FnMut(SubmitStep, u32, RunResult),
    ) -> bool {
        use SubmitStep::*;

        let mut total = RunResult {
            ok: self.ready.into(),
            ..RunResult::default()
        };
        if self.ready {
            apply(Begin, 0, total);
            for index in 0..self.boxes {
                let result = run_box(index);
                // Retain the failing variant's estimate and count the failed
                // slice in the dispatch-wide diagnostic.
                total = RunResult {
                    us: total.us.wrapping_add(result.us),
                    slices: total.slices.wrapping_add(result.slices),
                    ..result
                };
                if total.ok == 0 {
                    break;
                }
            }
            apply(Record, 0, total);
        }

        for index in 0..self.shadows {
            apply(ReleaseShadow, index, total);
        }
        apply(FreeBuffers, 0, total);

        if total.ok != 0 {
            for slot in 0..crate::texture::SLOTS as u32 {
                if self.writes & (1 << slot) != 0 {
                    apply(Invalidate, slot, total);
                }
            }
            if let Some(mask) = self.log_textures {
                apply(LogDispatch, 0, total);
                for slot in 0..crate::texture::SLOTS as u32 {
                    if mask & (1 << slot) != 0 {
                        apply(LogTexture, slot, total);
                    }
                }
            }
        } else {
            apply(LogError, 0, total);
        }
        total.ok != 0
    }
}

// Metal aligns dynamic threadgroup buffers after the kernel's own storage.
// Preserve the native uint32_t arithmetic, including overflow during rounding.
pub const BUFFERS: usize = 31;
const MAX_MEMORY: u32 = 32768;

fn aligned(bytes: u32) -> u32 {
    bytes.wrapping_add(15) & !15
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ImageBlock {
    pub(crate) width: u32,
    pub(crate) height: u32,
    min_width: u32,
    min_height: u32,
    pub(crate) pixel_bytes: u32,
    base: u32,
    pub(crate) tile: u32,
}

#[repr(u32)]
#[derive(Default)]
enum MemoryStatus {
    #[default]
    Ready,
    MissingTileSize,
    InvalidDimensions,
    MissingLength,
    OverLimit,
}

#[repr(C)]
#[derive(Default)]
pub struct Memory {
    status: MemoryStatus,
    width: u32,
    height: u32,
    total: u32,
    slot: u32,
    length: u32,
    lengths: [u16; BUFFERS],
}

pub fn image_end(base: u32, width: u32, height: u32, bytes: u32) -> u32 {
    base.wrapping_add(aligned(width.wrapping_mul(height).wrapping_mul(bytes)))
}

pub fn memory(
    block: ImageBlock,
    threads: [u32; 3],
    shared: u32,
    mask: u32,
    mut lengths: impl FnMut(usize) -> (u32, u32),
) -> Memory {
    let mut plan = Memory::default();
    if block.tile != 0 && (block.width == 0 || block.height == 0) {
        plan.status = MemoryStatus::MissingTileSize;
        return plan;
    }
    let mut own = shared;
    if block.pixel_bytes != 0 || block.tile != 0 {
        let axis =
            |bound: u32, local: u32, min: u32| (if bound == 0 { local } else { bound }).max(min);
        plan.width = axis(block.width, threads[0], block.min_width);
        plan.height = axis(block.height, threads[1], block.min_height);
        if !(1..=1024).contains(&plan.width) || !(1..=1024).contains(&plan.height) {
            plan.status = MemoryStatus::InvalidDimensions;
            return plan;
        }
        if block.pixel_bytes != 0 {
            own = image_end(block.base, plan.width, plan.height, block.pixel_bytes);
        }
    }
    plan.total = aligned(own);
    for slot in 0..BUFFERS {
        if mask & (1 << slot) == 0 {
            continue;
        }
        let (bound, required) = lengths(slot);
        let length = bound.max(required);
        if length == 0 {
            plan.status = MemoryStatus::MissingLength;
            plan.slot = slot as u32;
            break;
        }
        let length = aligned(length);
        plan.total = plan.total.wrapping_add(length);
        if length > MAX_MEMORY || plan.total > MAX_MEMORY {
            plan.status = MemoryStatus::OverLimit;
            plan.slot = slot as u32;
            plan.length = length;
            break;
        }
        plan.lengths[slot] = length as u16;
    }
    plan
}

#[repr(C)]
pub struct Placement {
    pub(crate) offsets: [u32; BUFFERS],
    pub(crate) total: u32,
}

pub fn place(shared: u32, lengths: &[u16; BUFFERS]) -> Placement {
    // NIR lowering can add a flush mailbox after dispatch planning.
    let mut total = aligned(shared);
    let offsets = from_fn(|slot| {
        let offset = total;
        total = total.wrapping_add(u32::from(lengths[slot]));
        offset
    });
    Placement { offsets, total }
}

const _: () = {
    assert!(size_of::<ImageBlock>() == 28 && align_of::<ImageBlock>() == 4);
    assert!(offset_of!(ImageBlock, width) == 0 && offset_of!(ImageBlock, height) == 4);
    assert!(offset_of!(ImageBlock, min_width) == 8 && offset_of!(ImageBlock, min_height) == 12);
    assert!(offset_of!(ImageBlock, pixel_bytes) == 16 && offset_of!(ImageBlock, base) == 20);
    assert!(offset_of!(ImageBlock, tile) == 24);
    assert!(size_of::<Memory>() == 88 && align_of::<Memory>() == 4);
    assert!(offset_of!(Memory, status) == 0 && offset_of!(Memory, width) == 4);
    assert!(offset_of!(Memory, height) == 8 && offset_of!(Memory, total) == 12);
    assert!(offset_of!(Memory, slot) == 16 && offset_of!(Memory, length) == 20);
    assert!(offset_of!(Memory, lengths) == 24);
    assert!(size_of::<Placement>() == 128 && align_of::<Placement>() == 4);
    assert!(offset_of!(Placement, offsets) == 0 && offset_of!(Placement, total) == 124);
};

// What a compute shader actually uses, including accesses through dynamic
// buffer indices. One hardware lane runs every round of its virtual thread.
#[derive(Default)]
#[cfg_attr(native_coarsen_test, derive(Debug, PartialEq))]
#[repr(C)]
pub(crate) struct Usage {
    pub(crate) buf_used_mask: u32,
    pub(crate) buf_write_mask: u32,
    pub(crate) tex_read_mask: u32,
    pub(crate) tex_write_mask: u32,
    pub(crate) tex_query_mask: u32,
    pub(crate) smp_mask: u32,
    pub(crate) retile_ok: bool,
    pub(crate) coarsen_ok: bool,
    pub(crate) has_subgroup: bool,
    pub(crate) has_barrier: bool,
    pub(crate) bar_in_loop: bool,
    pub(crate) bar_if_phi: bool,
}

// Mesa supplies the texture opcode or the intrinsic name before any source is read.
#[repr(u8)]
pub(crate) enum Access {
    Query,
    Fetch,
    Sample,
    BufferRead,
    BufferWrite,
    ImageStore,
    Local,
    Subgroup,
    Other,
}

impl Access {
    pub(crate) fn texture(op: u32) -> Self {
        use crate::texture::tmu::Operation;
        match Operation::from(op) {
            Operation::Size | Operation::Levels => Self::Query,
            Operation::Fetch | Operation::FetchMs => Self::Fetch,
            _ => Self::Sample,
        }
    }

    // Only store_ssbo places its value before the binding index. A
    // dynamic index must still count as an access to every buffer.
    pub(crate) fn intrinsic(name: &[u8]) -> (Self, Option<u32>) {
        match name {
            b"load_ubo" | b"load_ssbo" | b"get_ssbo_size" => (Self::BufferRead, Some(0)),
            b"store_ssbo" => (Self::BufferWrite, Some(1)),
            b"ssbo_atomic" | b"ssbo_atomic_swap" => (Self::BufferWrite, Some(0)),
            b"image_store" => (Self::ImageStore, Some(0)),
            b"load_local_invocation_id"
            | b"load_local_invocation_index"
            | b"load_workgroup_id"
            | b"load_num_workgroups"
            | b"load_workgroup_size"
            | b"barrier"
            | b"load_shared"
            | b"store_shared" => (Self::Local, None),
            b"load_subgroup_id"
            | b"load_num_subgroups"
            | b"load_subgroup_invocation"
            | b"load_subgroup_size" => (Self::Subgroup, None),
            _ => (Self::Other, None),
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Preparation {
    Drain,
    Buffer,
    Texture,
    Compile,
}

impl Usage {
    // A subgroup kernel may accept larger dispatches than the single
    // hardware group size advertised to an application querying the limit.
    pub(crate) fn thread_limit(&self, advertised: bool) -> u32 {
        if self.retile_ok || (self.coarsen_ok && !(advertised && self.has_subgroup)) {
            MAX_COARSENED_GROUP
        } else {
            MAX_GROUP
        }
    }

    pub(crate) fn prepare(
        &self,
        pending: bool,
        queued: bool,
        boxes: u32,
        mut perform: impl FnMut(Preparation, u32, bool) -> bool,
    ) -> bool {
        use Preparation::*;
        // Check every binding before pre-syncing or modifying scratch. Only
        // owned read-only inputs can share storage with a pending render.
        if pending {
            if !queued {
                perform(Drain, 0, false);
            }
            for (step, slots, reads) in [
                (Buffer, BUFFERS, self.buf_used_mask & !self.buf_write_mask),
                (
                    Texture,
                    crate::texture::SLOTS,
                    self.tex_read_mask & !self.tex_write_mask,
                ),
            ] {
                for i in 0..slots {
                    perform(step, i as u32, reads & (1 << i) != 0);
                }
            }
        }
        // No box may run until every variant is available.
        (1..=8).contains(&boxes) && (0..boxes).all(|i| perform(Compile, i, false))
    }

    pub(crate) fn new(shared_size: u32, buffers: u32) -> Self {
        Self {
            retile_ok: shared_size == 0 && buffers == 0,
            coarsen_ok: true,
            ..Self::default()
        }
    }

    pub(crate) fn barriers(&mut self, found: bool, in_loop: bool, bad_jump: bool) {
        self.has_barrier |= found;
        self.bar_in_loop |= in_loop;
        self.bar_if_phi |= bad_jump;
        self.coarsen_ok = !self.bar_if_phi;
    }

    pub(crate) fn track(&mut self, access: Access, index: Option<u32>, sampler: u32, name: &[u8]) {
        let bit = index.map(|i| 1 << (i & 31));
        match access {
            Access::Query => self.tex_query_mask |= bit.unwrap_or(0),
            Access::Fetch | Access::Sample => {
                self.tex_read_mask |= bit.unwrap_or(0);
                if matches!(access, Access::Sample) {
                    self.smp_mask |= 1 << (sampler & 31);
                }
            }
            Access::BufferRead | Access::BufferWrite => {
                let mask = bit.unwrap_or(u32::MAX);
                self.buf_used_mask |= mask;
                if matches!(access, Access::BufferWrite) {
                    self.buf_write_mask |= mask;
                }
            }
            Access::ImageStore => self.tex_write_mask |= bit.unwrap_or(0),
            Access::Local => self.retile_ok = false,
            Access::Subgroup => {
                self.retile_ok = false;
                self.has_subgroup = true;
            }
            Access::Other => {
                let contains = |part: &[u8]| name.windows(part.len()).any(|s| s == part);
                self.has_subgroup |= [
                    b"subgroup".as_slice(),
                    b"quad",
                    b"shuffle",
                    b"ballot",
                    b"vote",
                ]
                .into_iter()
                .any(contains);
                self.retile_ok &= !self.has_subgroup && !contains(b"shared");
            }
        }
    }
}

const _: () = {
    assert!(size_of::<Usage>() == 32 && align_of::<Usage>() == 4);
    assert!(size_of::<Access>() == 1);
    assert!(Access::Query as u8 == 0);
    assert!(Access::Fetch as u8 == 1);
    assert!(Access::Sample as u8 == 2);
    assert!(Access::BufferRead as u8 == 3);
    assert!(Access::BufferWrite as u8 == 4);
    assert!(Access::ImageStore as u8 == 5);
    assert!(Access::Local as u8 == 6);
    assert!(Access::Subgroup as u8 == 7);
    assert!(Access::Other as u8 == 8);
    assert!(offset_of!(Usage, buf_used_mask) == 0);
    assert!(offset_of!(Usage, buf_write_mask) == 4);
    assert!(offset_of!(Usage, tex_read_mask) == 8);
    assert!(offset_of!(Usage, tex_write_mask) == 12);
    assert!(offset_of!(Usage, tex_query_mask) == 16);
    assert!(offset_of!(Usage, smp_mask) == 20);
    assert!(offset_of!(Usage, retile_ok) == 24);
    assert!(offset_of!(Usage, coarsen_ok) == 25);
    assert!(offset_of!(Usage, has_subgroup) == 26);
    assert!(offset_of!(Usage, has_barrier) == 27);
    assert!(offset_of!(Usage, bar_in_loop) == 28);
    assert!(offset_of!(Usage, bar_if_phi) == 29);
};

// The parameter UBO occupies the start of the scratch BO. Each setBytes
// upload and the first readable zero binding start at a 256-byte boundary.
pub(crate) const SCRATCH_BYTES: u32 = 64 << 10;
const ZERO_BYTES: u32 = 4 << 10;

#[repr(C)]
pub(crate) struct Scratch {
    next: u32,
    zero: u32,
}

#[repr(u32)]
pub(crate) enum BufferAction {
    Client,
    Copy,
    Clear,
    Reuse,
    TooLarge,
    Unbound,
}

#[repr(C)]
pub(crate) struct BufferBinding {
    pub(crate) action: BufferAction,
    pub(crate) offset: u32,
    pub(crate) size: u32,
}

impl Scratch {
    fn reserve(&mut self, size: u32) -> Option<u32> {
        let offset = self.next.checked_next_multiple_of(256)?;
        let end = offset.checked_add(size)?;
        if end > SCRATCH_BYTES {
            return None;
        }
        self.next = end;
        Some(offset)
    }

    pub(crate) fn bind(
        &mut self,
        bytes: u32,
        client: bool,
        offset: u32,
        size: u32,
        used: bool,
        written: bool,
    ) -> BufferBinding {
        use BufferAction::*;

        let binding = |action, offset, size| BufferBinding {
            action,
            offset,
            size,
        };
        if bytes != 0 {
            return match self.reserve(bytes) {
                Some(start) => binding(Copy, start, bytes),
                None => binding(TooLarge, 0, bytes),
            };
        }
        if client {
            return binding(Client, offset, size);
        }
        // MetalPerformanceShaders omits declared buffers a variant never
        // reads. Keep their placeholder at offset zero until a read needs
        // storage, then share the cleared region across all missing inputs.
        if written {
            return binding(Unbound, 0, 0);
        }
        if !used || self.zero != 0 {
            return binding(Reuse, self.zero, ZERO_BYTES);
        }
        let Some(start) = self.reserve(ZERO_BYTES) else {
            return binding(Unbound, 0, 0);
        };
        self.zero = start;
        binding(Clear, start, ZERO_BYTES)
    }
}

const _: () = {
    assert!(size_of::<Scratch>() == 8 && align_of::<Scratch>() == 4);
    assert!(offset_of!(Scratch, next) == 0 && offset_of!(Scratch, zero) == 4);
    assert!(size_of::<BufferBinding>() == 12 && align_of::<BufferBinding>() == 4);
    assert!(offset_of!(BufferBinding, action) == 0 && offset_of!(BufferBinding, offset) == 4);
    assert!(offset_of!(BufferBinding, size) == 8);
    assert!(BufferAction::Client as u32 == 0 && BufferAction::Copy as u32 == 1);
    assert!(BufferAction::Clear as u32 == 2 && BufferAction::Reuse as u32 == 3);
    assert!(BufferAction::TooLarge as u32 == 4 && BufferAction::Unbound as u32 == 5);
};

// The connection entry point caches either result. Supplying an explicit
// backend instead always drains outstanding jobs and starts a fresh device.
pub(crate) fn initialize(
    supplied: bool,
    initialized: bool,
    ready: bool,
    reset: impl FnOnce(),
    start: impl FnOnce() -> bool,
    publish: impl FnOnce(bool),
    cache: impl FnOnce(),
) -> bool {
    if supplied {
        reset();
    } else if initialized {
        return ready;
    }
    let ok = start();
    publish(ok);
    if ok && !supplied {
        cache();
    }
    ok
}
