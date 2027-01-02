//! V3D 7.1.7 offline command-list workload from test_v3d71_cl.c at 80058580.
//! Keep the real shader compiler, offline submissions and independent decoder.
#![allow(
    unsafe_code,
    reason = "Stationary offline device, mapped buffers and command lists"
)]

use crate::abi::{Buffer, Device, DeviceInfo, SubmitCl, SubmitTfu};
use crate::device_ffi::{self, allocate_buffer, release_buffer};
use crate::job::{
    self, Surface,
    draw::Draw,
    format::*,
    render::{Job, Target},
};
use crate::job_ffi::{self, draw::encode, finish, render::destroy, setup};
use crate::offline_ffi;
use crate::shader::{
    RenderPipeline,
    ffi::{
        destroy_pipeline,
        quad::{self, Case},
    },
};
use core::ffi::{CStr, c_char};
use core::mem::MaybeUninit;
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicU32, Ordering};
use std::boxed::Box;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::{eprintln, println};

mod output;
mod targets;
pub(crate) use output::Output;

static FAILURES: AtomicU32 = AtomicU32::new(0);
const SCREEN: [u32; 2] = [1920, 1080];
const CLEAR: u32 = 2;
const COLOR: [f32; 4] = [0.1, 0.2, 0.4, 1.0];

macro_rules! check {
    ($ok:expr, $($args:tt)*) => {
        if !$ok {
            $crate::command_list::failure(file!(), line!(), format_args!($($args)*));
        }
    };
}
pub(crate) use check;

pub(crate) fn failure(file: &str, line: u32, message: core::fmt::Arguments<'_>) {
    FAILURES.fetch_add(1, Ordering::Relaxed);
    eprintln!("FAIL {file}:{line}: {message}");
}

// SAFETY: The fixture in device_mesa.c uses the pinned Mesa device layout
// and pipe_box. Both surfaces are 32-bit pixels and borrow separate mappings.
unsafe extern "C" {
    fn pectin_cl_granularity(info: *const DeviceInfo) -> f32;
    fn pectin_cl_tile(dst: &Surface, src: &Surface);
}

struct Scene<'a> {
    dev: *mut Device,
    dir: &'a Path,
    log: Output,
    vb: *mut Buffer,
    texture: Surface,
    fb: Surface,
    pipe: RenderPipeline,
}

impl Scene<'_> {
    fn quad(&self, pipeline: &RenderPipeline, size: [u32; 2]) -> Draw {
        Draw::quad(pipeline, self.vb, &self.texture, size)
    }
}

/// # Safety
/// Lend a live offline device and release the resulting buffer after use.
unsafe fn buffer(dev: *mut Device, size: u32, name: &CStr) -> *mut Buffer {
    // SAFETY: The offline allocator maps the entire requested size.
    let bo = unsafe { allocate_buffer(dev, size, name.as_ptr(), true) };
    // SAFETY: A successful allocation returns a live, readable BO.
    assert!(!bo.is_null() && unsafe { !(*bo).map.is_null() && (*bo).size >= size });
    bo
}

/// # Safety
/// Keep the device and all buffers borrowed by the surface live through completion.
unsafe fn clear(dev: *mut Device, fb: &Surface) -> Box<Job> {
    let mut job = Box::<Job>::new_uninit();
    // SAFETY: The control lists point back into this fixed heap allocation.
    // Setup initializes it in place and copies the color and attachment.
    unsafe {
        assert!(setup::begin_color(
            dev,
            job.as_mut_ptr(),
            null_mut(),
            fb,
            null(),
            CLEAR,
            &COLOR
        ));
        job.assume_init()
    }
}

/// # Safety
/// Supply a complete exclusive job with all attachments still resident.
unsafe fn end(job: &mut Job, name: &str) -> SubmitCl {
    let mut submit = MaybeUninit::uninit();
    // SAFETY: The encoder initializes every output field even on rejection.
    unsafe {
        check!(finish::end(job, submit.as_mut_ptr()), "job {name} end");
        submit.assume_init()
    }
}

/// # Safety
/// Keep the device live through the eventual release of both mappings.
unsafe fn texture(dev: *mut Device) -> (*mut Buffer, Surface) {
    const SIZE: u32 = 256;
    // SAFETY: The mappings are independent and both layouts have four bytes
    // per pixel. The offline TFU records a submission without writing memory.
    unsafe {
        let src = buffer(dev, SIZE * SIZE * 4, c"tex_linear");
        let pixels =
            core::slice::from_raw_parts_mut((*src).map.cast::<u32>(), (SIZE * SIZE) as usize);
        for (index, px) in pixels.iter_mut().enumerate() {
            let (x, y) = (index % 256, index / 256);
            *px = if ((x >> 5) ^ (y >> 5)) & 1 != 0 {
                0xffff8000
            } else {
                0xff0040ff
            };
        }
        let linear = job::raster_surface(src, 0, SIZE, SIZE, SIZE * 4, BGRA8_UNORM);
        let dst = buffer(dev, job::uif_size(SIZE, SIZE, RGBA8_UNORM), c"tex_uif");
        let tiled = job::uif_surface(dst, 0, SIZE, SIZE, BGRA8_UNORM);
        let mut tfu = MaybeUninit::<SubmitTfu>::uninit();
        assert!(
            job_ffi::encode_tfu(&linear, &tiled, tfu.as_mut_ptr()),
            "TFU encode"
        );
        let t = tfu.assume_init();
        check!(t.ios == (SIZE << 16 | SIZE), "TFU ios");
        check!(
            (t.icfg >> 23) & 15 == 0 && (t.icfg >> 16) & 127 == 4,
            "TFU icfg raster->RGBA8"
        );
        check!(
            matches!((t.v71_ioc >> 12) & 15, 6 | 7),
            "TFU ioc UIF format"
        );
        check!(
            t.v71_ioc >> 16 == tiled.padded_height_ub,
            "TFU ioc padded height"
        );
        check!(t.iis == SIZE, "TFU iis = stride in pixels");
        check!(job_ffi::submit_tfu(dev, &t), "TFU submit");
        let tiling = if tiled.tiling == job::UIF_XOR {
            "UIF_XOR"
        } else {
            "UIF_NO_XOR"
        };
        println!(
            "TFU: {SIZE}x{SIZE} raster -> {tiling} (padded height {} UIF blocks): icfg=0x{:08x} iia=0x{:08x} iis={} ioa=0x{:08x} ios=0x{:08x} ioc=0x{:08x}",
            tiled.padded_height_ub, t.icfg, t.iia, t.iis, t.ioa, t.ios, t.v71_ioc
        );
        pectin_cl_tile(&tiled, &linear);
        (src, tiled)
    }
}

/// # Safety
/// Lend a live idle device and release the resulting buffer after all draws.
unsafe fn vertices(dev: *mut Device) -> *mut Buffer {
    let data: [[f32; 4]; 6] = [
        [-0.5, 0.5, 0.0, 0.0],
        [0.5, 0.5, 1.0, 0.0],
        [-0.5, -0.5, 0.0, 1.0],
        [0.5, 0.5, 1.0, 0.0],
        [0.5, -0.5, 1.0, 1.0],
        [-0.5, -0.5, 0.0, 1.0],
    ];
    // SAFETY: A fresh page-aligned, non-overlapping mapping fits all six vertices.
    unsafe {
        let bo = buffer(dev, size_of_val(&data) as u32, c"vertices");
        (*bo).map.cast::<[[f32; 4]; 6]>().write(data);
        bo
    }
}

/// # Safety
/// Use a live offline device exclusively until all synchronous jobs finish.
unsafe fn run(dev: *mut Device, dir: &Path) -> bool {
    // SAFETY: Initialization supplied the complete Mesa information record,
    // including VPM size. All command lists stay stationary until destruction.
    // Each BO and shader outlives the last referring job and decoder pass.
    unsafe {
        quad::texel_fetch(dev);
        let info = &*(*dev).devinfo;
        println!(
            "device: V3D {}.{} rev {}, {} QPUs, VPM {} bytes, clipper granularity {:.0}, CLE readahead {}, draw-index record {}",
            info.version / 10,
            info.version % 10,
            info.revision,
            info.qpu_count,
            info.vpm_size.assume_init(),
            pectin_cl_granularity(info),
            info.cle_readahead,
            if (*dev).has_draw_index_record {
                "yes"
            } else {
                "no"
            }
        );
        let log = Output::open(dir, "quad_pipeline.txt");
        let Some(pipe) = quad::build(dev, Case::Quad, Some(&log)) else {
            check!(false, "pipeline compile");
            return false;
        };
        quad::report(dev, &pipe, &log);
        drop(log);
        println!(
            "pipeline: cs {}, vs {}, fs {} QPU instructions; VPM bin As={} Vc={} Ve={}, render As={} Vc={} Ve={}",
            pipe.cs.qpu_count,
            pipe.vs.qpu_count,
            pipe.fs.qpu_count,
            pipe.vpm_bin_as,
            pipe.vpm_bin_vc,
            pipe.vpm_bin_ve,
            pipe.vpm_as,
            pipe.vpm_vc,
            pipe.vpm_ve
        );

        let [w, h] = SCREEN;
        let framebuffer = buffer(dev, w * h * 4, c"framebuffer");
        let fb = job::raster_surface(framebuffer, 0, w, h, w * 4, BGRA8_UNORM);
        let mut a = clear(dev, &fb);
        let sa = end(&mut a, "A");
        check!(
            a.store_bounds.coordinates()[2] == 0,
            "clear cannot preserve the previous image"
        );
        targets::edge(dev, fb);
        check!(
            sa.bcl_start == sa.bcl_end,
            "clear-only job must not have a binning list"
        );
        let log = Output::open(dir, "validate.txt");
        let (errors, st) = log.validate(c"== job A (clear) ==\n", &a, &sa);
        output::report("job A (clear)", errors, &st);
        check!(st.draws == 0 && st.supertiles > 0, "job A shape");
        output::dump(dir, "clear.clif", &a, &sa);
        check!(finish::submit(dev, &sa), "job A submit");

        let (src, texture) = texture(dev);
        let vb = vertices(dev);
        let mut scene = Scene {
            dev,
            dir,
            log,
            vb,
            texture,
            fb,
            pipe,
        };
        let mut b = clear(dev, &fb);
        let draw = scene.quad(&scene.pipe, SCREEN);
        check!(encode(&mut b, &draw), "job B draw");
        let sb = end(&mut b, "B");
        check!(sb.bcl_start != sb.bcl_end, "draw job needs a binning list");
        let (errors, st) = scene
            .log
            .validate(c"== job B (textured quad) ==\n", &b, &sb);
        output::report("job B (quad)", errors, &st);
        check!(st.draws == 1 && st.shader_records == 1, "job B shape");
        scene.log.negative(&b, &sb, texture.bo);
        scene.resolve();
        scene.layers();
        scene.points();
        scene.depth_bias();
        scene.sampler();
        drop(scene.log);

        output::dump(dir, "quad.clif", &b, &sb);
        check!(finish::submit(dev, &sb), "job B submit");
        for bo in [
            framebuffer,
            texture.bo,
            vb,
            scene.pipe.cs.bo,
            scene.pipe.vs.bo,
            scene.pipe.fs.bo,
        ] {
            let handle = (*bo).handle;
            check!(
                sb.bo_handles[..sb.bo_handle_count as usize].contains(&handle),
                "job B BO list misses handle {handle}"
            );
        }
        println!(
            "job B: bcl 0x{:08x}..0x{:08x} rcl 0x{:08x}..0x{:08x} qma 0x{:08x} qms {} qts 0x{:08x}, {} BOs",
            sb.bcl_start,
            sb.bcl_end,
            sb.rcl_start,
            sb.rcl_end,
            sb.qma,
            sb.qms,
            sb.qts,
            sb.bo_handle_count
        );
        destroy(&mut a);
        destroy(&mut b);
        destroy_pipeline(dev, &mut scene.pipe);
        for bo in [vb, texture.bo, src, framebuffer] {
            release_buffer(dev, bo);
        }
        true
    }
}

// SAFETY: The standalone executable supplies one main, with the system
// argument vector kept alive and terminated until it returns.
#[unsafe(export_name = "main")]
extern "C" fn command_list(argc: i32, argv: *const *const c_char) -> i32 {
    let mut gpu = Box::<offline_ffi::Offline>::new_uninit();
    let mut device = MaybeUninit::<Device>::uninit();
    let dev = device.as_mut_ptr();
    // SAFETY: argv[1] exists only when argc > 1. The device and its backend
    // stay stationary and are released only after the final synchronous use.
    unsafe {
        let dir = if argc > 1 {
            Path::new(std::ffi::OsStr::from_bytes(
                CStr::from_ptr(*argv.add(1)).to_bytes(),
            ))
        } else {
            Path::new("out/test")
        };
        let _ = std::fs::DirBuilder::new().mode(0o755).create(dir);
        offline_ffi::initialize(gpu.as_mut_ptr());
        if !device_ffi::initialize(dev, offline_ffi::OFFLINE.table, gpu.as_mut_ptr().cast()) {
            eprintln!("FAIL: device init");
            return 1;
        }
        let complete = run(dev, dir);
        device_ffi::finish(dev);
        if !complete {
            return 1;
        }
        let failures = FAILURES.load(Ordering::Relaxed);
        println!(
            "{}: {failures} failure(s); outputs in {}/",
            if failures == 0 { "PASSED" } else { "FAILED" },
            dir.display()
        );
        i32::from(failures != 0)
    }
}
