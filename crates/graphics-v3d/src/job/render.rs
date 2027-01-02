//! Job records and supertile coverage shared with the native packet packers.
//! Translated from the V3D 7.1 encoder in graphics/v3d/mfv3d_job.c.
//! Mesa 26.3.2 adaptations are covered by third_party/licenses/mesa.txt.

use super::Surface;
use crate::abi::{Buffer, Device, MAX_JOB_BOS, SubmitCl};
use core::mem::{align_of, offset_of, size_of};
pub(crate) use pectin_graphics_layout::Grid;

pub(crate) const LOAD: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Rect {
    pub(super) x0: i32,
    pub(super) y0: i32,
    pub(super) x1: i32,
    pub(super) y1: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct ControlList {
    pub job: *mut Job,
    pub bo: *mut Buffer,
    pub base: *mut u8,
    pub next: *mut u8,
    pub size: u32,
}

impl ControlList {
    pub(crate) fn offset(&self) -> u32 {
        self.next.addr().wrapping_sub(self.base.addr()) as u32
    }

    #[cfg(any(native_device_test, not(test)))]
    fn fits(&self, bytes: u32) -> bool {
        self.offset().wrapping_add(bytes) < self.size
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct DepthTarget {
    pub surf: Surface,
    pub layer_stride: u32,
    pub load: bool,
    pub store: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Target {
    pub surf: Surface,
    pub load: u32,
    pub store: bool,
    pub clear: [f64; 4],
    pub resolve: Surface,
    pub layer_stride: u32,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Pool {
    pub bcl: *mut Buffer,
    pub rcl: *mut Buffer,
    pub indirect: *mut Buffer,
    pub tile_alloc: *mut Buffer,
    pub tile_state: *mut Buffer,
    pub tiles: u32,
    pub bcl_size: u32,
    pub indirect_size: u32,
}

#[repr(C)]
#[cfg_attr(native_device_test, derive(Clone))]
pub(crate) struct Job {
    pub store_bounds: Rect,
    pub dev: *mut Device,
    pub bcl: ControlList,
    pub rcl: ControlList,
    pub indirect: ControlList,
    pub bcl_bo: *mut Buffer,
    pub rcl_bo: *mut Buffer,
    pub indirect_bo: *mut Buffer,
    pub tile_alloc: *mut Buffer,
    pub tile_state: *mut Buffer,
    pub bos: [*mut Buffer; MAX_JOB_BOS],
    pub bo_count: u32,
    pub color: Surface,
    pub color1: Surface,
    pub has_color: bool,
    pub has_color1: bool,
    pub color1_out: bool,
    pub color1_store: bool,
    pub copy: Surface,
    pub has_copy: bool,
    pub copy_only: bool,
    pub draws_at: u32,
    pub zs: [DepthTarget; 2],
    pub has_zs: bool,
    pub zs_format: u32,
    pub clear_depth: f32,
    pub clear_stencil: u8,
    pub load: u32,
    pub clear_color: [f32; 4],
    pub width: u32,
    pub height: u32,
    pub tile_w: u32,
    pub tile_h: u32,
    pub draw_tiles_x: u32,
    pub draw_tiles_y: u32,
    pub draw_count: u32,
    pub failed: bool,
    pub pooled: bool,
    pub render_bbox_only: bool,
    pub perf_sync_bytes: u64,
    pub perf_skip_bytes: u64,
    pub perf_st_emit: u32,
    pub perf_st_grid: u32,
    pub bb_x0: u32,
    pub bb_y0: u32,
    pub bb_x1: u32,
    pub bb_y1: u32,
    pub tile_cover: bool,
    pub cover_draws: u32,
    pub cover_touch: [u32; 8],
    pub cover_full: [u32; 8],
    pub general: bool,
    pub nrt: u32,
    pub rt: [Target; 8],
    pub counting: bool,
    pub counted: bool,
    pub msaa: bool,
    pub layers: u32,
}

const _: () = {
    assert!(size_of::<Rect>() == 16 && align_of::<Rect>() == 4);
    assert!(size_of::<Grid>() == 16 && align_of::<Grid>() == 4);
    assert!(offset_of!(Grid, width) == 0 && offset_of!(Grid, height) == 4);
    assert!(offset_of!(Grid, columns) == 8 && offset_of!(Grid, rows) == 12);
    assert!(size_of::<ControlList>() == 40 && offset_of!(ControlList, size) == 32);
    assert!(size_of::<Pool>() == 56 && offset_of!(Pool, tiles) == 40);
    assert!(size_of::<DepthTarget>() == 48 && offset_of!(DepthTarget, load) == 44);
    assert!(size_of::<Target>() == 128 && offset_of!(Target, clear) == 48);
    assert!(offset_of!(Target, resolve) == 80 && offset_of!(Target, layer_stride) == 120);
    assert!(size_of::<Job>() == 2160 && align_of::<Job>() == 8);
    assert!(offset_of!(Job, bcl) == 24 && offset_of!(Job, indirect) == 104);
    assert!(offset_of!(Job, bcl_bo) == 144);
    assert!(offset_of!(Job, bos) == 184 && offset_of!(Job, bo_count) == 696);
    assert!(offset_of!(Job, color) == 704 && offset_of!(Job, copy) == 792);
    assert!(offset_of!(Job, zs) == 840 && offset_of!(Job, has_zs) == 936);
    assert!(offset_of!(Job, load) == 952 && offset_of!(Job, width) == 972);
    assert!(offset_of!(Job, failed) == 1000 && offset_of!(Job, perf_sync_bytes) == 1008);
    assert!(offset_of!(Job, bb_x0) == 1032 && offset_of!(Job, cover_touch) == 1056);
    assert!(offset_of!(Job, general) == 1120 && offset_of!(Job, rt) == 1128);
    assert!(offset_of!(Job, counting) == 2152 && offset_of!(Job, layers) == 2156);
};

#[cfg(native_device_test)]
impl From<[i32; 4]> for Rect {
    fn from([x0, y0, x1, y1]: [i32; 4]) -> Self {
        Self { x0, y0, x1, y1 }
    }
}

#[cfg(native_device_test)]
impl From<Rect> for [i32; 4] {
    fn from(r: Rect) -> Self {
        [r.x0, r.y0, r.x1, r.y1]
    }
}

impl Rect {
    #[cfg(any(
        native_command_list,
        all(feature = "compiler-test", feature = "hosted", not(test))
    ))]
    pub(crate) fn coordinates(self) -> [i32; 4] {
        [self.x0, self.y0, self.x1, self.y1]
    }

    #[cfg(any(native_device_test, not(test)))]
    fn intersects(self, other: Self) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1 && self.y0 < other.y1 && other.y0 < self.y1
    }

    #[cfg(any(native_device_test, not(test)))]
    fn clip(self, bounds: Self) -> Option<Self> {
        let r = Self {
            x0: self.x0.max(bounds.x0),
            y0: self.y0.max(bounds.y0),
            x1: self.x1.min(bounds.x1),
            y1: self.y1.min(bounds.y1),
        };
        (r.x0 < r.x1 && r.y0 < r.y1).then_some(r)
    }

    fn union(self, other: Self) -> Self {
        if self.x1 <= self.x0 || self.y1 <= self.y0 {
            return other;
        }
        Self {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    #[cfg(any(native_device_test, not(test)))]
    fn area(self) -> u64 {
        u64::from(self.x1.abs_diff(self.x0)) * u64::from(self.y1.abs_diff(self.y0))
    }
}

#[cfg(any(native_device_test, not(test)))]
struct Supertiles {
    bounds: Rect,
    width: i32,
    height: i32,
    columns: u32,
    rows: u32,
}

#[cfg(any(native_device_test, not(test)))]
impl Supertiles {
    fn new(job: &Job) -> Self {
        let grid = job.grid();
        Self {
            bounds: Rect {
                x0: 0,
                y0: 0,
                x1: job.width as i32,
                y1: job.height as i32,
            },
            width: (grid.width * job.tile_w) as i32,
            height: (grid.height * job.tile_h) as i32,
            columns: grid.columns,
            rows: grid.rows,
        }
    }

    // Locations are half-open pixel intervals. The last row or column may
    // cover less than the nominal size of a supertile.
    fn tile(&self, index: u32) -> Rect {
        let x = (index % self.columns) as i32;
        let y = (index / self.columns) as i32;
        Rect {
            x0: x * self.width,
            y0: y * self.height,
            x1: ((x + 1) * self.width).min(self.bounds.x1),
            y1: ((y + 1) * self.height).min(self.bounds.y1),
        }
    }

    fn intersecting(&self, rect: Rect) -> impl Iterator<Item = u32> + '_ {
        rect.clip(self.bounds).into_iter().flat_map(move |r| {
            let ys = r.y0 / self.height..=(r.y1 - 1) / self.height;
            ys.flat_map(move |y| {
                let xs = r.x0 / self.width..=(r.x1 - 1) / self.width;
                xs.map(move |x| y as u32 * self.columns + x as u32)
            })
        })
    }

    fn touch(&self, mask: &mut [u32; 8], rectangles: &[Rect]) {
        for &rect in rectangles {
            for index in self.intersecting(rect) {
                mask[index as usize / 32] |= 1 << (index % 32);
            }
        }
    }
}

impl Job {
    pub(crate) fn grid(&self) -> Grid {
        Grid::new(self.draw_tiles_x, self.draw_tiles_y, 255)
    }

    #[cfg(any(native_device_test, not(test)))]
    pub(crate) fn has_room(&self, bcl: u32, indirect: u32) -> bool {
        !self.failed && self.bcl.fits(bcl) && self.indirect.fits(indirect)
    }

    pub(crate) fn cover_usable(&self) -> bool {
        self.tile_cover
            && self.render_bbox_only
            && !self.general
            && !self.has_zs
            && self.has_color
            && self.load == LOAD
            && (self.draw_count > 0 || self.copy_only)
            && self.cover_draws == self.draw_count
    }

    pub(super) fn touched(&self, index: u32) -> bool {
        self.cover_touch[index as usize / 32] & (1 << (index % 32)) != 0
    }

    #[cfg(any(native_device_test, not(test)))]
    pub(crate) fn touches(&self, rect: Rect) -> bool {
        let tiles = Supertiles::new(self);
        tiles.intersecting(rect).any(|index| self.touched(index))
    }

    #[cfg(any(native_device_test, not(test)))]
    pub(crate) fn cover(&mut self, touch: &[Rect], full: &[Rect]) {
        self.cover_draws = self.cover_draws.wrapping_add(1);
        let tiles = Supertiles::new(self);
        tiles.touch(&mut self.cover_touch, touch);
        if full.is_empty() {
            return;
        }

        // Only sum areas when a region is known to be disjoint. Otherwise a
        // single rectangle must cover an entire tile to avoid loading it.
        let disjoint = full.len() <= 64
            && full
                .iter()
                .enumerate()
                .all(|(i, rect)| !full[i + 1..].iter().any(|&other| rect.intersects(other)));
        let mut area = [0u32; 256];
        for &rect in full {
            for index in tiles.intersecting(rect) {
                let tile = tiles.tile(index);
                let Some(part) = rect.clip(tile) else {
                    continue;
                };
                let sum = &mut area[index as usize];
                let pixels = part.area() as u32;
                *sum = if disjoint {
                    sum.wrapping_add(pixels)
                } else {
                    pixels
                };
                if *sum == tile.area() as u32 {
                    self.cover_full[index as usize / 32] |= 1 << (index % 32);
                }
            }
        }
    }

    #[cfg(any(native_device_test, not(test)))]
    pub(crate) fn render_pixels(&self) -> u64 {
        if !self.render_bbox_only || self.load != LOAD {
            return u64::from(self.width) * u64::from(self.height);
        }
        if self.bb_x1 <= self.bb_x0 || self.bb_y1 <= self.bb_y0 {
            return 0;
        }
        if !self.cover_usable() {
            return u64::from(self.bb_x1 - self.bb_x0) * u64::from(self.bb_y1 - self.bb_y0);
        }
        let tiles = Supertiles::new(self);
        (0..tiles.columns * tiles.rows)
            .filter(|&index| self.touched(index))
            .map(|index| tiles.tile(index).area())
            .sum()
    }

    #[cfg(any(native_device_test, not(test)))]
    pub(crate) fn can_copy(&self, copy: &Surface, only: bool) -> bool {
        let draws_ok = if only {
            self.draw_count == 0 && self.load == LOAD
        } else {
            self.draw_count != 0
        };
        draws_ok
            && !self.failed
            && !self.general
            && !self.has_zs
            && !self.has_color1
            && !self.has_copy
            && self.has_color
            && self.bo_count < MAX_JOB_BOS as u32
            && copy.format == self.color.format
            && copy.width == self.width
            && copy.height == self.height
    }

    fn bounding_box(&self) -> Rect {
        Rect {
            x0: self.bb_x0 as i32,
            y0: self.bb_y0 as i32,
            x1: self.bb_x1 as i32,
            y1: self.bb_y1 as i32,
        }
    }

    pub(super) fn expand(&mut self, rect: Rect) {
        let bounds = self.bounding_box().union(rect);
        self.bb_x0 = bounds.x0 as u32;
        self.bb_y0 = bounds.y0 as u32;
        self.bb_x1 = bounds.x1 as u32;
        self.bb_y1 = bounds.y1 as u32;
    }

    #[cfg(any(native_device_test, not(test)))]
    pub(crate) fn merge_coverage(&mut self, part: &mut Job) {
        let tiles = Supertiles::new(self);
        let bounds = part.bounding_box();
        let precise = part.tile_cover && part.cover_draws == part.draw_count;
        if precise {
            for (mask, added) in self.cover_touch.iter_mut().zip(part.cover_touch) {
                *mask |= added;
            }
        } else {
            tiles.touch(&mut self.cover_touch, &[bounds]);
        }
        // A caller may rely on pixels outside this region remaining intact.
        // Use the whole supertile bounds when no tighter mask is available.
        let mut covered = Rect::default();
        for index in tiles.intersecting(bounds) {
            if !precise || part.touched(index) {
                covered = covered.union(tiles.tile(index));
            }
        }
        if covered.x0 == covered.x1 {
            for index in tiles.intersecting(bounds) {
                covered = covered.union(tiles.tile(index));
            }
        }
        part.store_bounds = covered;
        self.expand(bounds);
        self.cover_draws = self.cover_draws.wrapping_add(part.draw_count);
        self.draw_count = self.draw_count.wrapping_add(part.draw_count);
    }

    #[cfg(any(native_device_test, not(test)))]
    pub(crate) fn attach_copy(&mut self, copy: Surface, rects: &[Rect], only: bool) {
        self.copy = copy;
        self.has_copy = true;
        self.copy_only |= only;
        let tiles = Supertiles::new(self);
        // When not every draw reports coverage, its bounding box still has
        // to include all of the copied rectangles.
        for r in rects.iter().filter_map(|r| r.clip(tiles.bounds)) {
            self.expand(r);
        }
        if self.tile_cover {
            tiles.touch(&mut self.cover_touch, rects);
        }
    }
}

#[derive(Default)]
pub(crate) struct Sync {
    pub synced: u64,
    pub skipped: u64,
}

impl Sync {
    pub(crate) fn record(&mut self, submit: &mut SubmitCl, index: usize, bo: &Buffer) {
        submit.bo_handles[index] = bo.handle;
        submit.bo_upload_bytes[index] = bo.upload_bytes;
        let mapped = !bo.map.is_null() || bo.client_mapped;
        let bytes = match bo.upload_bytes {
            0 if bo.size == u32::MAX => 0,
            0 => bo.size,
            written => written,
        };
        if bo.no_sync {
            submit.bo_nosync_mask |= 1u64 << index;
            if mapped {
                self.skipped += u64::from(bytes);
                // Only large CPU-mapped buffers benefit from userspace sync.
                submit.prefer_userspace_sync |= bo.size >= 65536 && bo.size != u32::MAX;
            }
        } else if mapped {
            self.synced += u64::from(bytes);
        }
    }
}

impl Job {
    pub(crate) fn uploads(&self) -> [(*mut Buffer, u32); 3] {
        [
            (self.bcl_bo, self.bcl.offset().max(1)),
            (self.rcl_bo, self.rcl.offset().max(1)),
            (self.indirect_bo, self.indirect.offset().max(1)),
        ]
    }
}
