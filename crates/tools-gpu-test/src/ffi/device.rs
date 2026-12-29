//! Ownership boundary for mfv3d.h and gpu_test_abi.c. Only this module opens
//! the single diagnostic device. Commands use synchronous submission, so the
//! CPU has exclusive access to private mappings between calls. The offline
//! backend and v3d71_hw.cpp zero the mappings before publication. The Pi
//! backend synchronizes caches in submit_cl, submit_tfu and submit_csd.
//! On the current driver, PECTIN_WAIT_RELEASE cancels pending jobs or waits
//! for dispatched work to retire even on timeout (v3d71_hw.cpp, wait_seqno).

use super::{
    native::timed,
    nir::{self, Kernel, Shader},
};
use crate::{
    cli::Options,
    workload::{self, Draw, Target},
};
use core::ffi::{CStr, c_char, c_void};
use core::ptr::{null, null_mut};
use pectin_graphics_v3d::diagnostic::{self as v3d, Context, Image};
pub(crate) use pectin_graphics_v3d::diagnostic::{Buffer, Surface};
use std::ffi::CString;

pub(super) type Handle = *mut c_void;

#[derive(Clone, Copy)]
#[repr(u32)]
pub(crate) enum Format {
    Bgra = v3d::BGRA8_UNORM,
    Depth = v3d::D32F,
    DepthStencil = v3d::D24S8,
}

// SAFETY: gpu_test_abi.c checks the V3D surface layout and keeps
// self-referential jobs at stable addresses.
// gpu_nir_abi.c implements deserialization with the pinned Mesa version.
unsafe extern "C" {
    fn pectin_gpu_open(offline: bool) -> Handle;
    fn pectin_gpu_close(device: Handle, counters: bool);
    fn pectin_gpu_kernel_us(device: Handle) -> u64;
    fn pectin_gpu_last_error(device: Handle) -> u32;
    fn pectin_gpu_tile(uif: *const Image, linear: *mut u32, store: bool);
    fn pectin_gpu_deserialize(device: Handle, bytes: *const u8, size: usize) -> Handle;
    fn ralloc_free(data: Handle);
    fn pectin_gpu_compile(
        device: Handle,
        vs: Handle,
        fs: Handle,
        components: *const u8,
        use_3d: bool,
        depth_only: bool,
        mask: u32,
        counts: *mut u32,
    ) -> Handle;
    fn pectin_gpu_pipeline_destroy(device: Handle, pipe: Handle);
    fn pectin_gpu_begin(
        device: Handle,
        color: *const Image,
        clear: *const f32,
        depth: *const Image,
        format: u32,
        store: bool,
    ) -> Handle;
    fn pectin_gpu_draw_init(
        pass: Handle,
        pipe: Handle,
        vb: Handle,
        stride: u32,
        offset: u32,
        first: u32,
        count: u32,
        width: u32,
        height: u32,
    );
    fn pectin_gpu_draw_texture(pass: Handle, tex: *const Image, linear: bool, ubo: Handle);
    fn pectin_gpu_draw_index(
        pass: Handle,
        index: Handle,
        size: u32,
        wide: bool,
        base: i32,
        ccw: bool,
    );
    fn pectin_gpu_draw_depth(pass: Handle, write: bool, always: bool);
    fn pectin_gpu_draw_stencil(pass: Handle, replace: bool, reference: u8);
    fn pectin_gpu_draw(pass: Handle) -> bool;
    fn pectin_gpu_validate(pass: Handle, name: *const c_char, dir: *const c_char) -> bool;
    fn pectin_gpu_submit(pass: Handle) -> bool;
    fn pectin_gpu_tiles(pass: Handle, state: bool, offset: *mut u32, size: *mut u32) -> *const u32;
    fn pectin_gpu_destroy(pass: Handle);
    fn pectin_gpu_compute_compile(device: Handle, cs: Handle, shared: *mut u32) -> Handle;
    fn pectin_gpu_dispatch(
        device: Handle,
        pipe: Handle,
        groups: u32,
        a: Handle,
        b: Handle,
        c: Handle,
        uniform: Handle,
    ) -> bool;
    fn pectin_gpu_compute_destroy(device: Handle, pipe: Handle);
}

pub(crate) struct Device {
    context: Context,
    pub offline: bool,
    pub(super) report_counters: bool,
    air: CString,
    dump: Option<CString>,
}

pub(crate) struct Pipeline<'a> {
    gpu: &'a Device,
    raw: Handle,
    pub counts: [u32; 3],
}

pub(crate) struct Compute<'a> {
    gpu: &'a Device,
    raw: Handle,
    pub shared: u32,
    kernel: Kernel,
}

pub(crate) struct Job<'a> {
    gpu: &'a Device,
    raw: Handle,
}

impl Device {
    /// # Safety
    /// Called once on the main thread. The optional MFAP payload must be
    /// trusted NIR from the matching test_air2nir build.
    pub(super) unsafe fn open(options: &Options<'_>) -> Option<Self> {
        // SAFETY: The caller serializes the process-wide signal probe and
        // starts the watchdog once. Success transfers a new context to us.
        let raw = unsafe { pectin_gpu_open(options.offline) };
        // SAFETY: pectin_gpu_open returns the device at the start of the
        // owned context. Only this thread uses it and all jobs are synchronous.
        let context = unsafe { Context::from_raw(raw) }?;
        Some(Self {
            context,
            offline: options.offline,
            report_counters: false,
            air: options.air.to_owned(),
            dump: options.dump.map(CStr::to_owned),
        })
    }

    pub fn kernel_us(&self) -> u64 {
        // SAFETY: The single submission thread owns this context.
        unsafe { pectin_gpu_kernel_us(self.context.as_ptr()) }
    }

    pub fn last_error(&self) -> u32 {
        // SAFETY: The single submission thread owns this context.
        unsafe { pectin_gpu_last_error(self.context.as_ptr()) }
    }

    pub fn buffer(&self, name: &CStr, words: usize) -> Result<Buffer<'_>, ()> {
        self.context.buffer(name, words).ok_or(())
    }

    pub fn raster(&self, name: &CStr, width: u32, height: u32) -> Result<Surface<'_>, ()> {
        self.context.raster(name, width, height).ok_or(())
    }

    pub fn tiled(&self, name: &CStr, format: Format) -> Result<Surface<'_>, ()> {
        let [w, h] = workload::TEXTURE;
        self.context.tiled(name, w, h, format as u32).ok_or(())
    }

    pub fn transfer(&self, input: &Surface<'_>, output: &mut Surface<'_>) -> Option<bool> {
        let tiling = if output.image().tiling == v3d::UIF_XOR {
            "UIF_XOR"
        } else {
            "UIF_NO_XOR"
        };
        let height = output.image().padded_height_ub;
        let tfu = input.transfer(output)?;
        let [icfg, iis, ios, ioc] = tfu.registers();
        println!(
            "         {tiling}, padded height {height} UIF blocks: icfg=0x{icfg:08x} iis={iis} ios=0x{ios:08x} ioc=0x{ioc:08x}"
        );
        // SAFETY: The single device owns the matching raster and tiled
        // allocations at TEXTURE dimensions. The destination is exclusively
        // borrowed until the synchronous operation completes.
        Some(timed(Some(c"TFU"), || unsafe { tfu.submit() }).0)
    }

    pub fn pipeline(&self, shader: Shader) -> Option<Pipeline<'_>> {
        // SAFETY: The device is live and compile takes both new NIR trees.
        unsafe {
            let (vs, fs, components) = nir::render(self.context.as_ptr(), shader);
            self.compile(vs, fs, components, shader)
        }
    }

    pub fn air_path(&self) -> &CStr {
        &self.air
    }

    // A missing pipeline skips the optional case. A compiler error fails it.
    pub fn air_pipeline(&self) -> Option<Result<Pipeline<'_>, ()>> {
        let data = workload::read_air(&self.air)?;
        let (components, vertex, fragment) = workload::air_stages(&data)?;
        // SAFETY: Only the trusted file bound at open is used. The parser
        // verifies both stage ranges before Mesa reads them synchronously.
        // Deserialization returns independent ralloc trees.
        unsafe {
            let vs = pectin_gpu_deserialize(self.context.as_ptr(), vertex.as_ptr(), vertex.len());
            let fs =
                pectin_gpu_deserialize(self.context.as_ptr(), fragment.as_ptr(), fragment.len());
            if vs.is_null() || fs.is_null() {
                ralloc_free(vs);
                ralloc_free(fs);
                return None;
            }
            workload::announce_air(&self.air);
            Some(self.compile(vs, fs, components, Shader::Quad).ok_or(()))
        }
    }

    /// # Safety
    /// Transfer two unique NIR trees built for this device, with the stated
    /// vertex layout. The native compiler consumes them even on failure.
    unsafe fn compile(
        &self,
        vs: Handle,
        fs: Handle,
        components: [u8; 2],
        shader: Shader,
    ) -> Option<Pipeline<'_>> {
        let use_3d = matches!(shader, Shader::Color | Shader::Depth | Shader::SampleDepth);
        let mut counts = [0; 3];
        // SAFETY: The two component counts and three program instruction
        // counts are borrowed only for this consuming call.
        let raw = unsafe {
            pectin_gpu_compile(
                self.context.as_ptr(),
                vs,
                fs,
                components.as_ptr(),
                use_3d,
                shader == Shader::Depth,
                u32::from(shader == Shader::SampleDepth),
                counts.as_mut_ptr(),
            )
        };
        (!raw.is_null()).then(|| Pipeline {
            gpu: self,
            raw,
            counts,
        })
    }

    pub fn encode<'a>(
        &'a self,
        name: &CStr,
        target: Target<'a>,
        draws: &[Draw<'a>],
    ) -> Option<Job<'a>> {
        // The largest diagnostic pass contains two draws. These fixed
        // workloads do not split a full control list across multiple jobs.
        if draws.len() > 2 {
            return None;
        }
        let color = target.color.map_or(null(), |s| s.image());
        let clear = target.clear.as_ref().map_or(null(), |c| c.as_ptr());
        let depth = target.depth.map_or(null(), |s| s.image());
        if color.is_null() && depth.is_null() {
            return None;
        }
        let format = target.depth_format.map_or(0, |f| f as u32);
        // SAFETY: The target borrows every supplied surface for the job's
        // lifetime. Clear values are copied on entry and the job never moves.
        let raw = unsafe {
            pectin_gpu_begin(
                self.context.as_ptr(),
                color,
                clear,
                depth,
                format,
                target.store,
            )
        };
        if raw.is_null() {
            return None;
        }
        let mut job = Job { gpu: self, raw };
        for draw in draws {
            if !job.draw(draw) {
                return None;
            }
        }
        let dir = self.dump.as_ref().map_or(null(), |dir| dir.as_ptr());
        // SAFETY: End and validate the exclusive job before exposing it to
        // submission. The native decoder consumes or copies both paths.
        let valid = unsafe { pectin_gpu_validate(raw, name.as_ptr(), dir) };
        valid.then_some(job)
    }

    pub fn compute(&self, kernel: Kernel) -> Option<Compute<'_>> {
        let mut shared = 0;
        // SAFETY: The compiler takes ownership of this live device's fresh
        // compute shader and writes a scalar on success.
        let raw = unsafe {
            pectin_gpu_compute_compile(
                self.context.as_ptr(),
                nir::compute(self.context.as_ptr(), kernel),
                &mut shared,
            )
        };
        (!raw.is_null()).then(|| Compute {
            gpu: self,
            raw,
            shared,
            kernel,
        })
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: All dependent jobs, pipelines and BOs borrow this device
        // and have already completed their last synchronous operation.
        unsafe { pectin_gpu_close(self.context.as_ptr(), self.report_counters) }
    }
}

pub(crate) fn tile(surface: &mut Surface<'_>, linear: &mut [u32], store: bool) {
    let image = surface.image();
    assert_ne!(image.tiling, v3d::RASTER);
    assert_eq!(image.format, Format::Bgra as u32);
    assert_eq!(linear.len(), (image.width * image.height) as usize);
    // SAFETY: The allocated UIF image and the distinct raster have
    // matching dimensions and four-byte elements. Mesa retains neither.
    unsafe { pectin_gpu_tile(image, linear.as_mut_ptr(), store) }
}

impl Drop for Pipeline<'_> {
    fn drop(&mut self) {
        // SAFETY: Every draw and job borrows the owned pipeline.
        unsafe { pectin_gpu_pipeline_destroy(self.gpu.context.as_ptr(), self.raw) }
    }
}

impl<'a> Job<'a> {
    fn draw(&mut self, draw: &Draw<'a>) -> bool {
        let end = u64::from(draw.first) + u64::from(draw.count);
        if let Some(index) = &draw.index {
            let bytes = if index.wide { 4 } else { 2 };
            if end * bytes > u64::from(index.bytes)
                || index.bytes as usize > index.buffer.word_count() * 4
            {
                return false;
            }
        } else if end.saturating_mul(draw.stride.into()) > draw.vertices.word_count() as u64 * 4 {
            return false;
        }
        // SAFETY: These setters copy scalar state into one native mf_draw.
        // All referenced pipeline and buffer owners are borrowed for 'a, so
        // their mappings outlive validation, submission and job destruction.
        unsafe {
            pectin_gpu_draw_init(
                self.raw,
                draw.pipe.raw,
                draw.vertices.as_ptr(),
                draw.stride,
                draw.offset,
                draw.first,
                draw.count,
                draw.size[0],
                draw.size[1],
            );
            if let Some(texture) = draw.texture {
                pectin_gpu_draw_texture(
                    self.raw,
                    texture.image(),
                    draw.linear,
                    draw.uniform.map_or(null_mut(), |u| u.as_ptr()),
                );
            }
            if let Some(index) = &draw.index {
                pectin_gpu_draw_index(
                    self.raw,
                    index.buffer.as_ptr(),
                    index.bytes,
                    index.wide,
                    index.base,
                    index.ccw,
                );
            }
            if let Some(depth) = draw.depth {
                pectin_gpu_draw_depth(self.raw, depth.write, depth.always);
            }
            if let Some(stencil) = draw.stencil {
                pectin_gpu_draw_stencil(self.raw, stencil.replace, stencil.reference);
            }
            pectin_gpu_draw(self.raw)
        }
    }

    pub fn submit(&self, phase: &'static CStr) -> bool {
        // SAFETY: Only a validated job reaches this call. Backend submission
        // synchronizes CPU and GPU accesses before returning.
        let (ok, wall) = timed(Some(phase), || unsafe { pectin_gpu_submit(self.raw) });
        if !self.gpu.offline {
            let status = if ok { "ok" } else { "FAILED" };
            println!(
                "         submit: {status}, kernel {} us, wall {wall} us",
                self.gpu.kernel_us()
            );
            if !ok {
                println!(
                    "         kernel returned 0x{:x} (0xe00002ca = kIOReturnIOError: GPU timeout or MMU fault; see UART log)",
                    self.gpu.last_error()
                );
            }
        }
        ok
    }

    pub fn tiles(&self, state: bool) -> Option<(u32, u32, impl Fn(usize) -> u32 + '_)> {
        let (mut offset, mut bytes) = (0, 0);
        // SAFETY: The job owns both tile BOs. On success the accessor
        // returns the map with its matching size and offset.
        let map = unsafe { pectin_gpu_tiles(self.raw, state, &mut offset, &mut bytes) };
        if map.is_null() || !map.is_aligned() {
            return None;
        }
        Some((offset, bytes, move |i| {
            assert!(i < bytes as usize / 4);
            // SAFETY: Read only whole aligned words after the blocking wait.
            // The closure cannot outlive this job.
            unsafe { map.add(i).read_volatile() }
        }))
    }
}

impl Drop for Job<'_> {
    fn drop(&mut self) {
        // SAFETY: Releases only job-owned allocations, also on partial setup.
        unsafe { pectin_gpu_destroy(self.raw) }
    }
}

impl Compute<'_> {
    pub fn run(
        &self,
        phase: &'static CStr,
        a: &Buffer<'_>,
        b: &Buffer<'_>,
        add: Option<(&Buffer<'_>, &Buffer<'_>)>,
    ) -> (bool, u64) {
        let (c, uniform) = match (self.kernel, add) {
            (Kernel::VecAdd, Some((c, u)))
                if c.word_count() == a.word_count() && u.word_count() >= 4 =>
            {
                (c.as_ptr(), u.as_ptr())
            }
            (Kernel::Shared, None) => (null_mut(), null_mut()),
            _ => return (false, 0),
        };
        if a.word_count() != b.word_count()
            || !a.word_count().is_multiple_of(nir::GROUP_SIZE as usize)
        {
            return (false, 0);
        }
        let groups = a.word_count() as u32 / nir::GROUP_SIZE;
        // SAFETY: The shader's group count fits every bound SSBO. The
        // optional UBO has at least 16 bytes and all BOs remain live until
        // this synchronous dispatch finishes and cache maintenance completes.
        timed((!self.gpu.offline).then_some(phase), || unsafe {
            pectin_gpu_dispatch(
                self.gpu.context.as_ptr(),
                self.raw,
                groups,
                a.as_ptr(),
                b.as_ptr(),
                c,
                uniform,
            )
        })
    }
}

impl Drop for Compute<'_> {
    fn drop(&mut self) {
        // SAFETY: No dispatch outlives the pipeline that it borrows.
        unsafe { pectin_gpu_compute_destroy(self.gpu.context.as_ptr(), self.raw) }
    }
}
