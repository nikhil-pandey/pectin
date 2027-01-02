//! Persistent job pool and render-list workload from Pectin's job_parity.c
//! and job_reference.inc at da5541d7. Allocation follows Mesa 26.3.2
//! v3dv_cmd_buffer.c and v3d_job.c. See third_party/licenses/mesa.txt.

use super::Offline;
use crate::abi::{Buffer, Device, DeviceInfo, SubmitCl};
use crate::job::render::{DepthTarget, Job, Pool, Rect, Target};
use crate::job::{Surface, raster_surface, uif_surface};
use crate::job_ffi::{
    finish::end,
    render::{copy_target, cover, destroy, release_pool, set_zs_targets},
    setup::{begin_color, begin_depth, begin_targets, call, v3d_choose_tile_size},
};
use crate::mesa_packets::{BranchToSubList, ReturnFromSubList};
use crate::offline_ffi::OFFLINE;
use crate::reference_commands::List;
use core::ffi::CStr;
use core::mem::zeroed;
use core::ptr::{self, null, null_mut};
use std::vec::Vec;

#[path = "render_clear.rs"]
mod clear;
#[path = "render_packets.rs"]
mod packets;

#[derive(Clone, Copy, Default)]
struct Allocation {
    handle: u32,
    size: u32,
    offset: u32,
    name: &'static [u8],
    no_sync: bool,
    upload: u32,
    external: *mut Buffer,
}

impl Allocation {
    fn borrowed(bo: &mut Buffer) -> Self {
        Self {
            handle: bo.handle,
            offset: bo.offset,
            external: bo,
            ..Self::default()
        }
    }
}

struct Reference {
    state: Job,
    buffers: Vec<Allocation>,
    bcl: List,
    rcl: List,
    indirect: List,
}

fn surface(a: &Surface, b: &Surface) {
    let words = |s: &Surface| {
        [
            s.offset,
            s.width,
            s.height,
            s.stride,
            s.padded_height_ub,
            s.tiling,
            s.format,
            s.levels,
        ]
    };
    assert_eq!(a.bo, b.bo);
    assert_eq!(words(a), words(b));
}

impl Reference {
    fn add(&mut self, bo: Allocation) {
        if !self.buffers.iter().any(|other| bo.handle == other.handle) {
            self.buffers.push(bo);
        }
    }

    fn branch(&mut self, part: &mut Self) {
        part.bcl.write(&ReturnFromSubList::default().pack());
        part.buffers[0].upload = part.bcl.offset as u32;
        part.buffers[2].upload = 1;
        self.add(part.buffers[0]);
        self.add(part.buffers[2]);
        self.bcl.write(
            &BranchToSubList {
                address: part.buffers[0].offset + part.state.draws_at,
                ..BranchToSubList::default()
            }
            .pack(),
        );
        // The 126x75 box touches the upper-left 2x2 cells of a 5x3 frame.
        part.state.store_bounds = [0, 0, 128, 128].into();
        self.state.cover_touch[0] = 0x63;
        self.state.cover_draws = 1;
        self.state.draw_count = 1;
        self.state.bb_x1 = 126;
        self.state.bb_y1 = 75;
    }

    fn submission(&mut self) -> [u32; 142] {
        let mut words = [0; 142];
        if self.state.failed {
            return words;
        }
        let bin = self.buffers[0].offset;
        let render = self.buffers[1].offset;
        words[..7].copy_from_slice(&[
            bin,
            bin + if self.state.draw_count > 0 {
                self.bcl.offset as u32
            } else {
                0
            },
            render,
            render + self.rcl.offset as u32,
            self.buffers[3].offset,
            self.buffers[3].size,
            self.buffers[4].offset,
        ]);
        words[72] = self.buffers.len() as u32;
        // Only the two unmapped tile allocations skip synchronization.
        words[74] = 0x18;
        self.buffers[0].upload = self.bcl.offset as u32;
        self.buffers[1].upload = self.rcl.offset as u32;
        self.buffers[2].upload = self.indirect.offset.max(1) as u32;
        for (index, bo) in self.buffers.iter().enumerate() {
            words[8 + index] = bo.handle;
            words[76 + index] = bo.upload;
            self.state.perf_sync_bytes += u64::from(bo.upload);
        }
        words
    }

    /// # Safety
    /// Supply the stationary job while the offline backend and the caller
    /// still own all registered BOs and their initialized list prefixes.
    unsafe fn compare(&self, actual: &Job) {
        let expected = &self.state;
        assert_eq!(
            (actual.failed, actual.pooled),
            (expected.failed, expected.pooled)
        );
        for (index, (list, bytes)) in [
            (&actual.bcl, &self.bcl),
            (&actual.rcl, &self.rcl),
            (&actual.indirect, &self.indirect),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(ptr::eq(list.job, actual));
            assert_eq!(list.size as usize, bytes.limit);
            assert_eq!(list.offset() as usize, bytes.offset);
            assert_eq!(list.bo, actual.bos[index]);
            assert!(!list.bo.is_null() && !list.base.is_null());
            // SAFETY: Setup acquired three live mapped BOs. Each compared
            // prefix has been emitted and checked against its allocation.
            unsafe {
                assert_eq!(list.base, (*list.bo).map.cast());
                assert!(list.size <= (*list.bo).size);
                let written = core::slice::from_raw_parts(list.base, bytes.offset);
                assert_eq!(
                    written,
                    &bytes.bytes[..bytes.offset],
                    "command list {index}"
                );
            }
        }
        assert_eq!(actual.bo_count as usize, self.buffers.len());
        assert_eq!(actual.draws_at, expected.draws_at);
        for (i, b) in self.buffers.iter().enumerate() {
            assert!(!actual.bos[i].is_null());
            // SAFETY: All registered BOs are retained through comparison.
            let a = unsafe { &*actual.bos[i] };
            assert_eq!((a.size, a.handle, a.offset), (b.size, b.handle, b.offset));
            assert_eq!((a.no_sync, a.upload_bytes), (b.no_sync, b.upload));
            assert_eq!(
                CStr::from_bytes_until_nul(&a.name).unwrap().to_bytes(),
                b.name
            );
        }
        let shape = |j: &Job| {
            [
                j.width,
                j.height,
                j.tile_w,
                j.tile_h,
                j.draw_tiles_x,
                j.draw_tiles_y,
            ]
        };
        assert_eq!(shape(actual), shape(expected));
        assert_eq!(
            (actual.has_color, actual.has_color1),
            (expected.has_color, expected.has_color1)
        );
        surface(&actual.color, &expected.color);
        surface(&actual.color1, &expected.color1);
        assert_eq!(actual.load, expected.load);
        assert_eq!(
            actual.clear_color.map(f32::to_bits),
            expected.clear_color.map(f32::to_bits)
        );
        assert_eq!(
            (actual.has_zs, actual.zs_format),
            (expected.has_zs, expected.zs_format)
        );
        assert_eq!(
            (actual.clear_depth, actual.clear_stencil),
            (expected.clear_depth, expected.clear_stencil)
        );
        for (a, b) in actual.zs.iter().zip(&expected.zs) {
            surface(&a.surf, &b.surf);
            assert_eq!(
                (a.layer_stride, a.load, a.store),
                (b.layer_stride, b.load, b.store)
            );
        }
        assert_eq!(
            (actual.layers, actual.msaa),
            (expected.layers, expected.msaa)
        );
        assert_eq!(
            (actual.general, actual.nrt),
            (expected.general, expected.nrt)
        );
        for (a, b) in actual
            .rt
            .iter()
            .zip(&expected.rt)
            .take(expected.nrt as usize)
        {
            surface(&a.surf, &b.surf);
            surface(&a.resolve, &b.resolve);
            assert_eq!(
                (a.layer_stride, a.load, a.store),
                (b.layer_stride, b.load, b.store)
            );
            assert_eq!(a.clear.map(f64::to_bits), b.clear.map(f64::to_bits));
        }
        assert_eq!(
            (actual.draw_count, actual.cover_draws),
            (expected.draw_count, expected.cover_draws)
        );
        assert_eq!(actual.cover_touch, expected.cover_touch);
        assert_eq!(
            <[i32; 4]>::from(actual.store_bounds),
            <[i32; 4]>::from(expected.store_bounds)
        );
    }
}

struct Script {
    device: *mut Device,
    pool: Pool,
    pages: [Allocation; 5],
    tiles: u32,
    handle: u32,
    address: u32,
    inputs: [Allocation; 2],
    completed: u32,
}

fn blank() -> Job {
    // SAFETY: Every raw pointer, integer, floating-point field and flag
    // in the initialized empty job has a valid all-zero representation.
    unsafe { zeroed() }
}

impl Script {
    fn allocate(&mut self, name: &'static [u8], request: u32, mapped: bool) -> Allocation {
        let size = request.next_multiple_of(4096);
        let offset = self.address;
        self.address += size + 4096;
        self.handle += 1;
        Allocation {
            handle: self.handle,
            size,
            offset,
            name,
            no_sync: !mapped,
            ..Allocation::default()
        }
    }

    fn reference(&mut self, mut state: Job) -> Reference {
        let mut max_class = 0;
        let mut total = 0;
        let mut count = 0;
        let mut include = |i: u32, s: Surface| {
            if !s.bo.is_null() {
                let class = clear::class(s.format);
                max_class = max_class.max(class);
                total += 4 << class;
                count = i + 1;
            }
        };
        if state.general {
            for i in 0..state.nrt {
                include(i, state.rt[i as usize].surf);
            }
        } else {
            include(0, state.color);
            include(1, state.color1);
        }
        // SAFETY: The device's immutable V3D 7.1 info spans the script.
        // Ask the same pinned Mesa routine with independently derived inputs.
        unsafe {
            v3d_choose_tile_size(
                (*self.device).devinfo,
                count.max(1),
                max_class,
                total.max(4),
                state.msaa,
                false,
                &mut state.tile_w,
                &mut state.tile_h,
            );
        }
        state.draw_tiles_x = state.width.div_ceil(state.tile_w);
        state.draw_tiles_y = state.height.div_ceil(state.tile_h);
        let tiles = state.layers * state.draw_tiles_x * state.draw_tiles_y;
        let mut pages = if state.pooled {
            self.pages
        } else {
            [Allocation::default(); 5]
        };
        let rcl = 65536 + 1024 * (state.layers - 1) + 512;
        if pages[0].handle == 0 {
            let (bin, indirect) = if state.pooled {
                (8192, 16384)
            } else {
                (65536, 262144)
            };
            pages[0] = self.allocate(b"BCL", bin + 512, true);
            pages[1] = self.allocate(b"RCL", rcl, true);
            pages[2] = self.allocate(b"indirect", indirect + 512, true);
        } else if pages[1].size < rcl {
            pages[1] = self.allocate(b"RCL", rcl, true);
        }
        if !state.pooled || self.tiles < tiles {
            pages[3] = self.allocate(
                b"tile_alloc",
                (64 * tiles).next_multiple_of(4096) + 8192 + 524288,
                false,
            );
            pages[4] = self.allocate(b"TSDA", 256 * tiles, false);
            if state.pooled {
                self.tiles = tiles;
            }
        }
        let list = |bo: Allocation| {
            let size = (bo.size - 512) as usize;
            List::new(size, size, 0)
        };
        let mut reference = Reference {
            state,
            buffers: pages.to_vec(),
            bcl: list(pages[0]),
            rcl: list(pages[1]),
            indirect: list(pages[2]),
        };
        reference.prologue();
        reference
    }

    fn color(
        &mut self,
        job: &mut Job,
        first: Surface,
        second: Option<Surface>,
        clear: bool,
        pooled: bool,
    ) -> Reference {
        let mut expected = blank();
        expected.color = first;
        expected.has_color = true;
        expected.has_color1 = second.is_some();
        expected.color1 = second.unwrap_or_default();
        expected.load = if clear { 2 } else { 1 };
        expected.clear_depth = 1.0;
        expected.width = first.width;
        expected.height = first.height;
        expected.layers = 1;
        expected.pooled = pooled;
        let values = [0.5, 0.25, 0.75, 1.0];
        if clear {
            expected.clear_color = values;
        }
        let pool = if pooled {
            &raw mut self.pool
        } else {
            null_mut()
        };
        // SAFETY: The stationary job and optional idle pool are exclusive.
        // The separate surface records retain their BOs through teardown.
        assert!(unsafe {
            begin_color(
                self.device,
                job,
                pool,
                &first,
                second.as_ref().map_or(null(), ptr::from_ref),
                expected.load,
                if clear { &values } else { null() },
            )
        });
        let mut reference = self.reference(expected);
        if second.is_some() {
            reference.add(self.inputs[1]);
        }
        reference.add(self.inputs[0]);
        reference
    }

    fn targets(
        &mut self,
        job: &mut Job,
        targets: &[Target],
        dimensions: [u32; 2],
        samples: u32,
        layers: u32,
    ) -> Reference {
        let mut expected = blank();
        expected.general = true;
        expected.pooled = true;
        expected.width = dimensions[0];
        expected.height = dimensions[1];
        expected.layers = layers.max(1);
        expected.msaa = samples == 4;
        expected.clear_depth = 1.0;
        expected.rt[..targets.len()].copy_from_slice(targets);
        for (i, target) in targets.iter().enumerate() {
            if !target.surf.bo.is_null() {
                expected.nrt = i as u32 + 1;
            }
            if samples == 1 || target.surf.bo.is_null() {
                expected.rt[i].resolve = Surface::default();
            } else if !target.resolve.bo.is_null() {
                expected.failed =
                    !matches!(target.surf.format, 0 | 1 | 3 | 5..=9 | 13..=17 | 20..=26);
            }
        }
        let input = if targets.is_empty() {
            null()
        } else {
            targets.as_ptr()
        };
        // SAFETY: The validated prefix and attachments stay live through
        // encoding. A zero count uses the original null input.
        let ok = unsafe {
            begin_targets(
                self.device,
                job,
                &mut self.pool,
                (input, targets.len() as u32),
                dimensions,
                samples,
                layers,
            )
        };
        assert_eq!(ok, !expected.failed);
        let mut reference = self.reference(expected);
        if !targets.is_empty() {
            reference.add(self.inputs[0]);
        }
        // The eight-target cases always include the wide surface last.
        // It shares its BO with the resolve output on accepted formats.
        if targets.len() == 8 {
            reference.add(self.inputs[1]);
        }
        reference
    }

    fn finish(&mut self, job: &mut Job, mut reference: Reference, succeeds: bool) {
        #[repr(C, align(8))]
        struct Output([u32; 142]);
        let mut output = Output([0x95959595; 142]);
        reference.render();
        assert_eq!(
            !reference.state.failed, succeeds,
            "reference job {}",
            self.completed
        );
        let expected = reference.submission();
        let state = &reference.state;
        super::counters::snapshot();
        // SAFETY: The script owns the job and its disjoint list mappings.
        // end clears the entire aligned output before interpreting flags.
        let ok = unsafe { end(job, output.0.as_mut_ptr().cast::<SubmitCl>()) };
        let counters = super::counters::snapshot();
        assert_eq!(ok, succeeds, "job {}", self.completed);
        // SAFETY: All job and pool storage stays live until retire.
        unsafe { reference.compare(job) };
        assert_eq!(output.0, expected);
        assert_eq!(
            (job.perf_st_emit, job.perf_st_grid),
            (state.perf_st_emit, state.perf_st_grid)
        );
        assert_eq!(
            (job.perf_sync_bytes, job.perf_skip_bytes),
            (state.perf_sync_bytes, 0)
        );
        assert_eq!(
            u64::from_ne_bytes(counters[296..304].try_into().unwrap()),
            state.perf_sync_bytes
        );
        assert_eq!(
            u64::from_ne_bytes(counters[304..312].try_into().unwrap()),
            0
        );
        if state.pooled {
            self.pages.copy_from_slice(&reference.buffers[..5]);
        }
        self.completed += 1;
    }

    fn retire(&self, job: &mut Job) {
        // SAFETY: This workload encodes only. No GPU can retain a list.
        unsafe { destroy(job) };
    }
}

fn target(surf: Surface, load: u32, store: bool) -> Target {
    Target {
        surf,
        load,
        store,
        clear: [0.0; 4],
        resolve: Surface::default(),
        layer_stride: 0,
    }
}

impl Script {
    fn setup(&mut self) {
        let mut color = Buffer {
            handle: 7000,
            ..Buffer::default()
        };
        let mut resolve = Buffer {
            handle: 7131,
            ..Buffer::default()
        };
        self.inputs = [
            Allocation::borrowed(&mut color),
            Allocation::borrowed(&mut resolve),
        ];
        let surface = raster_surface(self.inputs[0].external, 128, 320, 177, 1280, 1);
        let depth = raster_surface(self.inputs[1].external, 0, 320, 177, 1280, 6);
        let mut job = blank();
        let mut parent = self.color(&mut job, surface, None, true, false);
        // SAFETY: The fresh job and all its BOs remain live until retire.
        unsafe { parent.compare(&job) };
        let mut targets = [target(Surface::default(), 0, false); 8];
        targets[0] = target(surface, 1, true);
        targets[0].layer_stride = 65536;
        let mut part = blank();
        let mut child = self.targets(&mut part, &targets[..1], [320, 177], 1, 1);
        // SAFETY: The parent and part have distinct command mappings,
        // retained BOs and stationary, exclusively borrowed job records.
        assert!(!unsafe { call(&mut job, &mut part) });
        part.draw_count = 1;
        part.render_bbox_only = true;
        part.bb_x1 = 126;
        part.bb_y1 = 75;
        child.state.draw_count = 1;
        // SAFETY: The first call rejected the unpopulated part. The same
        // owned lists now describe a single draw with nonempty bounds.
        assert!(unsafe { call(&mut job, &mut part) });
        parent.branch(&mut child);
        // SAFETY: Both stationary jobs still own their command storage.
        unsafe {
            parent.compare(&job);
            child.compare(&part);
        }
        self.finish(&mut job, parent, true);
        self.pages.copy_from_slice(&child.buffers[..5]);
        self.retire(&mut job);
        self.retire(&mut part);

        let pooled = self.color(&mut job, surface, None, false, true);
        // SAFETY: The fresh job and all its BOs remain live until retire.
        unsafe { pooled.compare(&job) };
        self.finish(&mut job, pooled, true);
        self.retire(&mut job);

        // SAFETY: The pool is idle and the depth surface retains its BO.
        assert!(unsafe {
            begin_depth(
                self.device,
                &mut job,
                &mut self.pool,
                &depth,
                2,
                true,
                (0.75, 21),
            )
        });
        let mut state = blank();
        state.pooled = true;
        state.layers = 1;
        state.width = 320;
        state.height = 177;
        state.has_zs = true;
        state.zs_format = 6;
        state.clear_depth = 0.75;
        state.clear_stencil = 21;
        state.zs[0] = DepthTarget {
            surf: depth,
            store: true,
            ..DepthTarget::default()
        };
        let mut depth_only = self.reference(state);
        depth_only.add(self.inputs[1]);
        // SAFETY: The fresh job and all its BOs remain live until retire.
        unsafe { depth_only.compare(&job) };
        self.finish(&mut job, depth_only, true);
        self.retire(&mut job);

        let wide = Surface {
            bo: self.inputs[1].external,
            format: 3,
            ..surface
        };
        let mrt = self.color(&mut job, wide, Some(surface), true, true);
        // SAFETY: The fresh job and all its BOs remain live until retire.
        unsafe { mrt.compare(&job) };
        self.finish(&mut job, mrt, true);
        self.retire(&mut job);

        targets[0].resolve = Surface {
            bo: self.inputs[1].external,
            ..surface
        };
        targets[7].surf = wide;
        for format in 0..=51 {
            targets[0].surf.format = format;
            let reference = self.targets(&mut job, &targets, [320, 177], 4, 1);
            // SAFETY: The fresh job and all its BOs remain live until retire.
            unsafe { reference.compare(&job) };
            let accepted = !reference.state.failed;
            self.finish(&mut job, reference, accepted);
            self.retire(&mut job);
        }
        for layers in [0, 2, 256, 1] {
            let reference = self.targets(&mut job, &targets[..2], [64, 32], 1, layers);
            // SAFETY: The fresh job and all its BOs remain live until retire.
            unsafe { reference.compare(&job) };
            self.finish(&mut job, reference, true);
            self.retire(&mut job);
        }
        for (count, height, samples, layers) in [
            (1, 32, 4, 2),
            (1, 32, 1, 257),
            (9, 32, 1, 1),
            (1, 32, 2, 1),
            (0, 0, 1, 1),
        ] {
            let input = if count == 0 { null() } else { targets.as_ptr() };
            // SAFETY: Invalid dimensions, counts or sample combinations
            // are rejected before borrowing a target prefix or allocating.
            assert!(!unsafe {
                begin_targets(
                    self.device,
                    &mut job,
                    &mut self.pool,
                    (input, count),
                    [64, height],
                    samples,
                    layers,
                )
            });
        }
    }

    fn rendering(&mut self) {
        let mut first = Buffer {
            handle: 8000,
            offset: 0x60100000,
            ..Buffer::default()
        };
        let mut second = Buffer {
            handle: 8001,
            offset: 0x70100000,
            ..Buffer::default()
        };
        self.inputs = [
            Allocation::borrowed(&mut first),
            Allocation::borrowed(&mut second),
        ];
        let image = uif_surface(self.inputs[0].external, 1024, 640, 480, 0);
        let resolve = raster_surface(self.inputs[1].external, 64, 640, 480, 2560, 0);
        let mut job = blank();
        // Preserve the exact binary64 values from the original C hex
        // literals, including the BGR10_XR rounding boundary.
        let colors = [
            [0.0, f64::from(0.3f32), 0.5, 1.0],
            [-1.0, -0.5, 0.125, 0.875],
            [1.001, -123.0, 16.25, 123456.875],
            [
                0x3e60000000000000,
                0x3e78000000000000,
                0x3f10000000000000,
                0x3ff0020000000000,
            ]
            .map(f64::from_bits),
            [1e10, -1e10, 65504.0, 65520.0],
            [
                0xbfe7efefefefeff1,
                0xbfe7efefefefeff0,
                0xbfe7efefefefefef,
                0x3ff0000000000000,
            ]
            .map(f64::from_bits),
        ];
        for format in (0..=51).chain([58]) {
            let mut rt = target(Surface { format, ..image }, 2, true);
            for color in colors {
                rt.clear = color;
                let reference = self.targets(&mut job, &[rt], [640, 480], 1, 1);
                self.finish(&mut job, reference, true);
                self.retire(&mut job);
            }
        }

        let mut rt = target(image, 1, false);
        let mut late = self.targets(&mut job, &[rt], [640, 480], 4, 1);
        job.rt[0].resolve = resolve;
        late.state.rt[0].resolve = resolve;
        let before = late.buffers.len();
        late.add(self.inputs[1]);
        self.finish(&mut job, late, true);
        assert_eq!(job.bo_count as usize, before + 1);
        assert_eq!(job.bos[before], self.inputs[1].external);
        self.retire(&mut job);

        let mut zs = [
            DepthTarget {
                surf: uif_surface(self.inputs[0].external, 1024, 640, 480, 7),
                layer_stride: 655360,
                ..DepthTarget::default()
            },
            DepthTarget {
                surf: raster_surface(self.inputs[1].external, 128, 640, 480, 640, 21),
                layer_stride: 327680,
                ..DepthTarget::default()
            },
        ];
        for mode in 0..16 {
            zs[0].load = mode & 1 != 0;
            zs[0].store = mode & 2 != 0;
            zs[1].load = mode & 4 != 0;
            zs[1].store = mode & 8 != 0;
            let mut reference = self.targets(&mut job, &[], [640, 480], 1, 2);
            // SAFETY: Both aspect BOs outlive the two-layer recording.
            unsafe { set_zs_targets(&mut job, zs, 7, 0.25, 0x82) };
            reference.state.has_zs = true;
            reference.state.zs_format = 7;
            reference.state.clear_depth = 0.25;
            reference.state.clear_stencil = 0x82;
            reference.state.zs = zs;
            reference.add(self.inputs[0]);
            reference.add(self.inputs[1]);
            self.finish(&mut job, reference, true);
            self.retire(&mut job);
        }

        let rect = Rect::from([99, 31, 203, 173]);
        for draws in 0..2 {
            let mut reference = self.color(&mut job, image, None, false, true);
            job.draw_count = draws;
            // SAFETY: The destination and rectangle are disjoint immutable
            // inputs. The backing BO stays live through end and destruction.
            assert!(unsafe { copy_target(&mut job, &resolve, &rect, 1, draws == 0) });
            reference.state.draw_count = draws;
            reference.state.has_copy = true;
            reference.state.copy_only = draws == 0;
            reference.state.copy = resolve;
            reference.add(self.inputs[1]);
            self.finish(&mut job, reference, true);
            self.retire(&mut job);
        }

        rt.store = true;
        for mode in 0..16 {
            let mut reference = if mode & 1 != 0 {
                self.targets(&mut job, &[rt], [640, 480], 1, 1)
            } else {
                self.color(&mut job, image, None, false, true)
            };
            for state in [&mut job, &mut reference.state] {
                state.draw_count = 1;
                state.counted = mode & 2 != 0;
                state.tile_cover = true;
                state.render_bbox_only = true;
                state.bb_x1 = 505;
                state.bb_y1 = 199;
            }
            let touch = [[1, 1, 50, 50], [128, 64, 320, 128]].map(Rect::from);
            let touched = mode & 4 != 0;
            let full = mode & 8 != 0;
            // SAFETY: The immutable slices may overlap each other and
            // contain the requested zero, one or two rectangles.
            unsafe {
                cover(
                    &mut job,
                    touch.as_ptr(),
                    if touched { 2 } else { 0 },
                    &touch[1],
                    u32::from(full),
                )
            };
            reference.state.cover_draws = 1;
            reference.state.cover_touch[0] = if touched { 0x7001 } else { 0 };
            reference.state.cover_full[0] = if full { 0x7000 } else { 0 };
            self.finish(&mut job, reference, true);
            self.retire(&mut job);
        }

        for which in 0..3 {
            let mut reference = self.color(&mut job, image, None, false, true);
            job.draw_count = 1;
            reference.state.draw_count = 1;
            let (list, expected, size) = match which {
                0 => (&mut job.bcl, &mut reference.bcl, reference.state.draws_at),
                1 => (&mut job.rcl, &mut reference.rcl, 51),
                _ => (&mut job.indirect, &mut reference.indirect, 20),
            };
            list.size = size;
            expected.limit = size as usize;
            self.finish(&mut job, reference, false);
            assert!(job.failed);
            self.retire(&mut job);
        }
    }
}

pub(super) fn run(gpu: &mut Offline) {
    // SAFETY: These descriptors contain raw pointers, booleans, integer
    // fields and opaque bytes. Each accepts the original zero initializer.
    let (mut info, mut device): (DeviceInfo, Device) = unsafe { zeroed() };
    info.version = 71;
    info.cle_readahead = 512;
    device.devinfo = &raw mut info;
    device.ops = OFFLINE.table;
    device.backend = ptr::from_mut(gpu).cast();
    let mut script = Script {
        device: &raw mut device,
        pool: Pool {
            bcl_size: 8192,
            indirect_size: 16384,
            ..Pool::default()
        },
        pages: [Allocation::default(); 5],
        tiles: 0,
        handle: 0,
        address: 0x00100000,
        inputs: [Allocation::default(); 2],
        completed: 0,
    };
    script.setup();
    script.rendering();
    assert_eq!(script.completed, 416);
    // SAFETY: Every borrowing job has been retired. Return all five
    // remaining allocations to the same stationary offline backend.
    unsafe { release_pool(script.device, &mut script.pool) };
    assert_eq!(gpu.allocation_state(), (0, script.handle, script.address));
}
