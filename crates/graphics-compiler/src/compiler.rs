//! Workgroup selection and adaptive dispatch slicing for Metal compute pipelines.
#![forbid(unsafe_code)]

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
    whole: Dimensions,
    groups: Dimensions,
    grid: Dimensions,
    count: u32,
    boxes: [WorkgroupBox; 8],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Slice {
    base: Dimensions,
    groups: Dimensions,
    not_first: u32,
    not_last: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct RunResult {
    us: u64,
    slices: u32,
    us_per_wg: f32,
    peak_us: f32,
    ok: u32,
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

// Metal aligns dynamic threadgroup buffers after the kernel's own storage.
// Preserve the native uint32_t arithmetic, including overflow during rounding.
pub const BUFFERS: usize = 31;
const MAX_MEMORY: u32 = 32768;

fn aligned(bytes: u32) -> u32 {
    bytes.wrapping_add(15) & !15
}

#[repr(C)]
pub struct ImageBlock {
    width: u32,
    height: u32,
    min_width: u32,
    min_height: u32,
    pixel_bytes: u32,
    base: u32,
    tile: u32,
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
    offsets: [u32; BUFFERS],
    total: u32,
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
