//! WindowServer geometry lookup and the actual V3D render lists.
use super::{Buffer, Draw, c_void, ptr, v3d};
use crate::pass_ffi::mip_cache::Pass;
use crate::resources::partial_clip;
use core::ffi::c_int;
use pectin_graphics_layout::image::format::RGBA8_UNORM;
use pectin_graphics_layout::transfer::raster_surface;

type Ptr = *mut c_void;

#[repr(C)]
struct Pipeline {
    raw: Ptr,
    fixed: *mut bool,
    vertex_read: *mut bool,
    fragment_read: *mut bool,
    vertex_mask: *mut u32,
    fragment_mask: *mut u32,
    translation: *mut c_int,
}

const _: () = assert!(size_of::<Pipeline>() == 56);

// SAFETY: The adapter exposes the native pipeline mutex and acquisition
// path, an empty mirror lookup, and the pass's original C bounds entry.
unsafe extern "C" {
    fn pectin_mip_pipeline() -> Pipeline;
    fn pectin_mip_release_pipeline(pipeline: Ptr);
    fn mfrp_can_join(pipeline: Ptr) -> c_int;
    fn pectin_mip_unmapped(context: Ptr, handle: u32, va: u32, size: *mut usize) -> *const c_void;
    fn mfrp_ws_bound_draws(
        pass: Ptr,
        lookup: unsafe extern "C" fn(Ptr, u32, u32, *mut usize) -> *const c_void,
        context: Ptr,
    );
    fn free(pass: Ptr);
}

pub(in crate::pass_ffi) fn joining() {
    // SAFETY: The fixture owns the initialized pipeline between queries.
    // Each query takes and releases its real lock. No worker is started.
    unsafe {
        let p = pectin_mip_pipeline();
        assert!(!p.raw.is_null());
        *p.vertex_read = true;
        *p.fragment_read = true;
        *p.translation = 0; // RP_X_DONE
        assert_eq!(mfrp_can_join(p.raw), 0);
        *p.fixed = true;
        assert_ne!(mfrp_can_join(p.raw), 0);
        *p.fragment_mask = 8;
        assert_eq!(mfrp_can_join(p.raw), 0);
        *p.fragment_mask = 0;
        *p.vertex_mask = 1;
        assert_eq!(mfrp_can_join(p.raw), 0);
        *p.vertex_mask = 0;
        *p.fragment_read = false;
        assert_eq!(mfrp_can_join(p.raw), 0);
        *p.fragment_read = true;
        *p.translation = 1; // RP_X_PENDING
        assert_eq!(mfrp_can_join(p.raw), 0);
        pectin_mip_release_pipeline(p.raw);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    List,
    Two,
    Unknown,
    Short,
    BadW,
    Strip,
    Clear,
    Clipped,
    Mixed,
    Full,
    Many,
    TooMany,
}

fn upload<T>(data: &T) -> Buffer {
    Buffer {
        map: ptr::from_ref(data).cast_mut().cast(),
        size: size_of::<T>() as u32,
        ..Buffer::default()
    }
}

pub(in crate::pass_ffi) fn separated_triangles(device: &v3d::OfflineDevice) {
    use Mode::*;
    const WIDTH: u32 = 1920;
    const HEIGHT: u32 = 1080;
    const LIMIT: usize = 64;
    let mut matrix = [0f32; 16];
    matrix[0] = 1.;
    matrix[5] = 1.;
    matrix[10] = 1.;
    let mut vertices = [[0f32; 12]; 6];
    for (v, [x, y]) in vertices.iter_mut().zip([
        [-0.98, 0.98],
        [-0.96, 0.98],
        [-0.98, 0.96],
        [0.98, -0.98],
        [0.96, -0.98],
        [0.98, -0.96],
    ]) {
        v[..4].copy_from_slice(&[x, y, 0., 1.]);
    }
    let indices = [2u16, 1, 0, 3, 5, 4];
    let vertex = upload(&vertices);
    let index = upload(&indices);
    let dst = device.buffer(WIDTH * HEIGHT * 4, c"coverage").unwrap();
    let surface = raster_surface(dst.as_ptr(), 0, WIDTH, HEIGHT, WIDTH * 4, RGBA8_UNORM);
    for mode in [
        List, Two, Unknown, Short, BadW, Strip, Clear, Clipped, Mixed, Full, Many, TooMany,
    ] {
        let pass = Pass::new();
        pass.shape(WIDTH, HEIGHT);
        let count = match mode {
            Two | Unknown | Mixed | Full => 2,
            Many | TooMany => LIMIT as u32 + u32::from(mode == TooMany),
            _ => 1,
        };
        let end = [if mode == Clipped { 64 } else { WIDTH }, HEIGHT];
        let load = if mode == Clear { 2 } else { 1 };
        // SAFETY: The target stays resident until all passes are released.
        // Each zeroed pass has fresh, stationary job storage.
        assert!(unsafe { device.begin_coverage(pass.job, surface, load, count, end) });
        matrix[15] = if mode == BadW { 0. } else { 1. };
        matrix[12] = if mode == Clipped { 1. } else { 0. };
        let transform = upload(&matrix);
        // SAFETY: The adapter supplies RP_BOUND_DRAWS zeroed native records.
        // No job or reader accesses them until bound_draws below.
        let draws = unsafe { &mut *pass.draws.cast::<[Draw; LIMIT]>() };
        draws[0] = Draw {
            vertex: &vertex,
            matrix: &transform,
            index: &index,
            index_bytes: 2,
            count: if mode == Two { 3 } else { 6 },
            strip: mode == Strip,
            vertex_bytes: if mode == Short { 80 } else { vertex.size },
            ..Draw::default()
        };
        match mode {
            Two => {
                draws[1] = draws[0];
                draws[1].ioff = 3 * size_of::<u16>() as u32;
            }
            Many | TooMany => {
                let first = draws[0];
                draws.fill(first);
            }
            Mixed | Full => {
                draws[1] = draws[0];
                draws[0] = Draw::default();
                if mode == Mixed && partial_clip(WIDTH, HEIGHT, 960, 540, 962, 542) {
                    draws[0].clip = [960, 540, 962, 542];
                }
            }
            _ => {}
        }
        // SAFETY: Uploads are immutable and live through lookup and encoding.
        // The mirror callback never accesses its context.
        let (emitted, grid, bounds) = unsafe {
            mfrp_ws_bound_draws(pass.raw, pectin_mip_unmapped, ptr::null_mut());
            device.finish_coverage(pass.job).unwrap()
        };
        match mode {
            List | Two | Mixed | Many => {
                assert_eq!(emitted, if mode == Mixed { 3 } else { 2 });
                assert_eq!(bounds, [0, 0, WIDTH as i32, HEIGHT as i32]);
            }
            Clipped => assert_eq!(emitted, 1),
            _ => assert_eq!(emitted, grid),
        }
        // SAFETY: Nothing was submitted. The pass owns only the job and
        // its own calloc allocation. Free them in that order.
        unsafe {
            v3d::destroy_job(pass.job);
            free(pass.raw);
        }
    }
    drop(dst);
    println!("PASS disjoint triangle coverage and conservative render lists");
}
