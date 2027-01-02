//! Grid, coverage, buffer and submission workloads from Pectin's
//! tests/graphics/{job_parity.c,job_reference.inc,grid_cases.h} at 83634774.
//! See third_party/licenses/mesa.txt for the V3D 7.1 adaptations.
use super::{
    add_buffer, copy_target, cover, destroy, finish_submission, release_pool, set_zs, touches,
};
use crate::abi::{Buffer, SubmitCl};
use crate::job::render::{Grid, Job, Pool, Rect};
use crate::job::{Surface, raster_surface};
use crate::offline_ffi::Offline;
use core::mem::zeroed;
use core::ptr::{self, null, null_mut};
use std::vec::Vec;

// In increasing area order the candidate shapes are 1x1, 1x2, 2x2,
// 2x3, ... . Compare all four fields as well as the original invariants.
pub(crate) fn expected_grid(x: u32, y: u32, budget: u32) -> [u32; 4] {
    for index in 0u32.. {
        let width = 1 + index / 2;
        let height = 1 + index.div_ceil(2);
        let columns = x.div_ceil(width);
        let rows = y.div_ceil(height);
        if columns.max(rows) <= 255 && columns * rows <= budget {
            return [width, height, columns, rows];
        }
    }
    unreachable!()
}

fn checked_grid(x: u32, y: u32, budget: u32) -> Grid {
    let actual = Grid::new(x, y, budget);
    assert_eq!(
        [actual.width, actual.height, actual.columns, actual.rows],
        expected_grid(x, y, budget)
    );
    actual
}

fn grids() {
    for x in 1..=256 {
        for y in 1..=256 {
            for limit in [255, 256] {
                let Grid {
                    width,
                    height,
                    columns,
                    rows,
                } = checked_grid(x, y, limit);
                assert!(columns <= 255 && rows <= 255 && columns * rows <= limit);
                assert!(width * columns >= x && height * rows >= y);
                assert!((columns - 1) * width < x && (rows - 1) * height < y);
                assert!(height == width || height == width + 1);
            }
        }
    }
    assert_eq!(checked_grid(16, 16, 256).rows, 16);
    assert_eq!(checked_grid(16, 16, 255).rows, 8);
}

fn empty_job() -> Job {
    // SAFETY: All fields are integer words, floating-point values, raw
    // pointers or flags. Empty jobs have no live allocations.
    unsafe { zeroed() }
}

fn surface(actual: &Surface, expected: &Surface) {
    let fields = |s: &Surface| {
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
    assert_eq!(actual.bo, expected.bo);
    assert_eq!(fields(actual), fields(expected));
}

type Bounds = [i32; 4];

fn overlaps(a: Bounds, b: Bounds) -> bool {
    a[0].max(b[0]) < a[2].min(b[2]) && a[1].max(b[1]) < a[3].min(b[3])
}

struct Region {
    tiles: Vec<Bounds>,
    touched: [u32; 8],
    full: [u32; 8],
}

impl Region {
    fn new(w: i32, h: i32, tile: u32) -> Self {
        let [side, height, columns, rows] =
            expected_grid((w as u32).div_ceil(tile), (h as u32).div_ceil(32), 255);
        let sw = (side * tile) as i32;
        let sh = (height * 32) as i32;
        let mut tiles = Vec::new();
        for index in 0..columns * rows {
            let x = (index % columns) as i32 * sw;
            let y = (index / columns) as i32 * sh;
            tiles.push([x, y, w.min(x + sw), h.min(y + sh)]);
        }
        Self {
            tiles,
            touched: [0; 8],
            full: [0; 8],
        }
    }

    fn mark(&mut self, touch: &[Bounds], halves: usize) {
        for (i, &tile) in self.tiles.iter().enumerate() {
            let bit = 1 << (i % 32);
            if touch.iter().any(|&r| overlaps(tile, r)) {
                self.touched[i / 32] |= bit;
            }
            // The first region covers the left half. The second is the
            // complementary right half. Their union fills every tile before
            // the overlapping third rectangle is ever supplied.
            let midpoint = self.tiles.last().unwrap()[2] / 2;
            if halves == 2 || (halves == 1 && tile[2] <= midpoint) {
                self.full[i / 32] |= bit;
            }
        }
    }

    fn touched(&self, index: usize) -> bool {
        self.touched[index / 32] & (1 << (index % 32)) != 0
    }

    fn check(&self, job: &Job, draws: u32, copy: &Surface, attached: bool) {
        assert_eq!((job.cover_draws, job.draw_count), (draws, draws));
        assert_eq!(job.cover_touch, self.touched);
        assert_eq!(job.cover_full, self.full);
        assert_eq!(
            [job.bb_x0, job.bb_y0, job.bb_x1, job.bb_y1],
            [0, 0, copy.width, copy.height]
        );
        let mut pixels = 0;
        for (i, &[x0, y0, x1, y1]) in self.tiles.iter().enumerate() {
            if self.touched(i) {
                pixels += ((x1 - x0) * (y1 - y0)) as u64;
            }
        }
        assert_eq!(job.render_pixels(), pixels);
        assert_eq!((job.bo_count, job.failed), (1, false));
        let mut expected = [null_mut(); 64];
        expected[0] = copy.bo;
        assert_eq!(job.bos, expected);
        assert_eq!((job.has_copy, job.copy_only), (attached, draws == 0));
        surface(&job.copy, copy);
    }
}

fn coverage(w: i32, h: i32, tile: u32) {
    let mut color = Buffer {
        handle: 1,
        ..Buffer::default()
    };
    let mut dest = Buffer {
        handle: 2,
        ..Buffer::default()
    };
    let mut job = empty_job();
    job.width = w as u32;
    job.height = h as u32;
    job.tile_w = tile;
    job.tile_h = 32;
    job.draw_tiles_x = job.width.div_ceil(tile);
    job.draw_tiles_y = job.height.div_ceil(32);
    job.has_color = true;
    job.tile_cover = true;
    job.render_bbox_only = true;
    job.load = 1;
    job.color = raster_surface(&mut color, 0, job.width, job.height, 4 * job.width, 0);
    let copy = Surface {
        bo: &mut dest,
        ..job.color
    };
    let boxes = [
        [-40, -30, 1, 1],
        [w - 1, h - 1, w + 10, h + 10],
        [w, 0, w + 1, h],
        [0, 0, w / 2, h],
        [w / 2, 0, w, h],
        [w / 3, 0, w, h],
        [0, 0, w, h],
    ];
    let rects = boxes.map(Rect::from);
    let mut region = Region::new(w, h, tile);
    // SAFETY: Both local BOs remain live. The two corners span the
    // frame and the array stays immutable for both attachment attempts.
    unsafe {
        assert!(!copy_target(&mut job, &copy, rects.as_ptr(), 2, false));
        assert!(copy_target(&mut job, &copy, rects.as_ptr(), 2, true));
    }
    region.mark(&boxes[..2], 0);
    region.check(&job, 0, &copy, true);
    job.has_copy = false;
    job.copy_only = false;
    for n in 0..7 {
        job.draw_count += 1;
        for r in &rects {
            // SAFETY: Each query lends one live rectangle. The missing
            // report for this draw makes every query conservative.
            assert!(unsafe { touches(&job, r) });
        }
        // SAFETY: The shared prefixes fit the seven initialized entries.
        unsafe { cover(&mut job, rects.as_ptr(), n, &rects[3], n % 4) };
        region.mark(&boxes[..n as usize], (n % 4) as usize);
        region.check(&job, n + 1, &copy, false);
        for (r, bounds) in rects.iter().zip(boxes) {
            let expected = region
                .tiles
                .iter()
                .enumerate()
                .any(|(i, &tile)| region.touched(i) && overlaps(tile, bounds));
            // SAFETY: Each query lends one live rectangle.
            assert_eq!(unsafe { touches(&job, r) }, expected);
        }
    }
    // SAFETY: The copy reuses the retained BO and all seven rectangles.
    assert!(unsafe { copy_target(&mut job, &copy, rects.as_ptr(), 7, false) });
    region.mark(&boxes, 0);
    region.check(&job, 7, &copy, true);
    // SAFETY: The already attached job rejects the empty null array.
    assert!(!unsafe { copy_target(&mut job, &copy, null(), 0, false) });
    for mode in 0..3 {
        let mut part = job.clone();
        part.tile_cover = mode != 0;
        if mode == 1 {
            part.cover_touch = [0; 8];
        }
        job.merge_coverage(&mut part);
        assert_eq!(<[i32; 4]>::from(part.store_bounds), [0, 0, w, h]);
        region.check(&job, 14 << mode, &copy, true);
    }
}

fn buffers() {
    let mut job = empty_job();
    let mut storage = [0u8; 128];
    for (cl, offset) in [(&mut job.bcl, 16), (&mut job.indirect, 32)] {
        cl.base = storage.as_mut_ptr();
        cl.next = cl.base.wrapping_add(offset);
        cl.size = 128;
    }
    for bytes in 0..130 {
        assert_eq!(job.has_room(bytes, 4), bytes < 112);
        assert_eq!(job.has_room(4, bytes), bytes < 96);
    }
    let mut buffers: [Buffer; 67] = core::array::from_fn(|_| Buffer::default());
    let bos = buffers.each_mut().map(ptr::from_mut);
    let depth = Surface {
        bo: bos[0],
        format: 6,
        ..Surface::default()
    };
    // SAFETY: The job retains the first local BO for the packed target.
    unsafe { set_zs(&mut job, Some(&depth), 7, 1, true, 0.125, 6) };
    assert!(job.has_zs && job.zs_format == 6);
    assert_eq!((job.clear_depth, job.clear_stencil), (0.125, 6));
    surface(&job.zs[0].surf, &depth);
    assert!(job.zs[0].load && job.zs[0].store);
    let mut expected = [null_mut(); 64];
    for (i, &bo) in bos.iter().enumerate() {
        // SAFETY: All pointers address distinct, stationary local BOs.
        // Only this thread writes their handles, before each insertion.
        unsafe {
            (*bo).handle = match i {
                0 | 1 => 0,
                4 => 3,
                _ => i as u32,
            };
            add_buffer(&mut job, bo);
        }
        // BOs 0 and 1 both have zero handles. Only BO 4 aliases an
        // earlier entry by its nonzero handle. Two entries exceed capacity.
        if i != 4 && i < 65 {
            expected[i - usize::from(i > 4)] = bo;
        }
        assert_eq!(job.bos, expected);
        assert_eq!(job.bo_count as usize, (i + 1 - usize::from(i >= 4)).min(64));
        assert_eq!(job.failed, i >= 65);
        assert_eq!(job.cover_draws, 0);
        assert_eq!((job.cover_touch, job.cover_full), ([0; 8], [0; 8]));
        assert_eq!([job.bb_x0, job.bb_y0, job.bb_x1, job.bb_y1], [0; 4]);
        assert_eq!(job.render_pixels(), 0);
        assert!(!job.has_copy && !job.copy_only);
        surface(&job.copy, &Surface::default());
    }
    assert!(job.failed && !job.has_room(1, 1));
    job.pooled = true;
    job.tile_alloc = bos[1];
    // SAFETY: Pooled teardown only detaches the lent local allocation.
    unsafe { destroy(&mut job) };
    assert!(job.tile_alloc.is_null());
    let mut pool = Pool {
        tiles: 1,
        bcl_size: 2,
        ..Pool::default()
    };
    // SAFETY: The empty pool has no live allocations. release_pool writes
    // every byte, including tail padding, before the byte comparison.
    unsafe {
        release_pool(null_mut(), &mut pool);
        assert_eq!(*(&raw const pool).cast::<[u8; 56]>(), [0; 56]);
    }
}

#[repr(align(8))]
struct Submission([u32; 142]);

fn submission(gpu: &Offline) {
    let mut commands = [0u8; 256];
    let base = commands.as_mut_ptr();
    let mut buffers: [Buffer; 64] = core::array::from_fn(|n| {
        let i = n as u32;
        Buffer {
            handle: i + 1,
            offset: i * 8192,
            size: if i == 33 { u32::MAX } else { 4096 * i },
            no_sync: i & 1 != 0,
            client_mapped: i & 2 != 0,
            map: if i & 4 != 0 { base.cast() } else { null_mut() },
            upload_bytes: if i & 8 != 0 { i * 200 } else { 0 },
            ..Buffer::default()
        }
    });
    let bos = buffers.each_mut().map(ptr::from_mut);
    let mut job = empty_job();
    job.bcl_bo = bos[0];
    job.rcl_bo = bos[1];
    job.indirect_bo = bos[2];
    job.tile_alloc = bos[3];
    job.tile_state = bos[4];
    for (cl, offset) in [
        (&mut job.bcl, 20),
        (&mut job.rcl, 45),
        (&mut job.indirect, 0),
    ] {
        cl.base = base;
        cl.next = base.wrapping_add(offset);
    }
    let mut expected = [0u32; 142];
    expected[..7].copy_from_slice(&[0x1000, 0x1014, 8192, 8237, 24576, 12288, 32768]);
    expected[72] = 64;
    expected[74..76].fill(0xaaaa_aaaa);
    expected[140] = 1;
    for (i, &bo) in bos.iter().enumerate() {
        // SAFETY: Each local buffer has a stable address and readable handle.
        unsafe { add_buffer(&mut job, bo) };
        expected[8 + i] = i as u32 + 1;
        expected[76 + i] = if i & 8 != 0 { i as u32 * 200 } else { 0 };
    }
    expected[76..79].copy_from_slice(&[20, 45, 1]);
    // The two original passes reset only the command uploads between
    // calls, then drain their combined frame counters. Mapped even BOs
    // sync and mapped odd BOs skip, using upload lengths before sizes.
    const SYNC: u64 = 1_454_465;
    const SKIP: u64 = 1_514_208;
    for pass in 0..2 {
        if pass == 1 {
            for &bo in &bos[..3] {
                // SAFETY: All three upload records remain exclusively owned.
                unsafe { (*bo).upload_bytes = 0 };
            }
        }
        let mut output = Submission([0; 142]);
        // SAFETY: The aligned zeroed 568-byte record accepts SubmitCl's
        // flags and integer fields. Borrow it in place to preserve padding.
        unsafe {
            let submit = &mut *output.0.as_mut_ptr().cast::<SubmitCl>();
            assert!(finish_submission(&mut job, submit, 0x1000, 0x1014));
        }
        assert_eq!(output.0, expected);
        assert_eq!((job.perf_sync_bytes, job.perf_skip_bytes), (SYNC, SKIP));
    }
    assert_eq!(gpu.take_sync_bytes(), [2 * SYNC, 2 * SKIP]);
}

pub(crate) fn run(gpu: &Offline) {
    grids();
    submission(gpu);
    buffers();
    for (width, height) in [(1, 1), (65, 127), (1280, 720), (3840, 2160), (16384, 16384)] {
        for tile in [8, 16, 32, 64] {
            coverage(width, height, tile);
        }
    }
}
