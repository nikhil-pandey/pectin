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
use core::mem::{align_of, offset_of, size_of};
use core::ptr::{null, null_mut};
use std::ffi::CString;

pub(super) type Handle = *mut c_void;

#[derive(Default)]
#[repr(C)]
struct Image {
    bo: Handle,
    offset: u32,
    width: u32,
    height: u32,
    stride: u32,
    padded_height: u32,
    tiling: u32,
    format: u32,
    levels: u32,
}

#[derive(Default)]
#[repr(C)]
struct Transfer {
    icfg: u32,
    iia: u32,
    iis: u32,
    ica: u32,
    iua: u32,
    ioa: u32,
    ios: u32,
    coef: [u32; 4],
    ioc: u32,
    handles: [u32; 4],
    pre: u32,
    post: u32,
}

const _: () = {
    assert!(size_of::<Image>() == 40 && align_of::<Image>() == 8);
    assert!(offset_of!(Image, bo) == 0 && offset_of!(Image, offset) == 8);
    assert!(offset_of!(Image, width) == 12 && offset_of!(Image, height) == 16);
    assert!(offset_of!(Image, stride) == 20 && offset_of!(Image, padded_height) == 24);
    assert!(offset_of!(Image, tiling) == 28 && offset_of!(Image, format) == 32);
    assert!(offset_of!(Image, levels) == 36);
    assert!(size_of::<Transfer>() == 72 && align_of::<Transfer>() == 4);
    assert!(offset_of!(Transfer, icfg) == 0 && offset_of!(Transfer, iis) == 8);
    assert!(offset_of!(Transfer, ios) == 24 && offset_of!(Transfer, ioc) == 44);
};

#[derive(Clone, Copy)]
#[repr(u32)]
pub(crate) enum Format {
    Bgra = 0,
    Depth = 5,
    DepthStencil = 6,
}

// SAFETY: mfv3d.h declares the buffer, surface and TFU APIs. gpu_test_abi.c
// checks record layouts and keeps self-referential jobs at stable addresses.
// gpu_nir_abi.c implements deserialization with the pinned Mesa version.
unsafe extern "C" {
    fn pectin_gpu_open(offline: bool) -> Handle;
    fn pectin_gpu_close(device: Handle, counters: bool);
    fn pectin_gpu_kernel_us(device: Handle) -> u64;
    fn pectin_gpu_last_error(device: Handle) -> u32;
    fn mf_bo_create(device: Handle, bytes: u32, name: *const c_char) -> Handle;
    fn mf_bo_destroy(device: Handle, bo: Handle);
    fn pectin_gpu_map(bo: Handle, bytes: u32) -> *mut u32;
    fn mf_surface_init_raster(
        out: *mut Image,
        bo: Handle,
        offset: u32,
        width: u32,
        height: u32,
        stride: u32,
        format: u32,
    );
    fn mf_surface_init_uif(
        out: *mut Image,
        bo: Handle,
        offset: u32,
        width: u32,
        height: u32,
        format: u32,
    );
    safe fn mf_surface_uif_size_fmt(width: u32, height: u32, format: u32) -> u32;
    fn mf_tfu_raster_to_uif(
        device: Handle,
        src: *const Image,
        dst: *const Image,
        out: *mut Transfer,
    ) -> bool;
    fn pectin_gpu_submit_tfu(device: Handle, tfu: *const Transfer) -> bool;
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
    raw: Handle,
    pub offline: bool,
    pub(super) report_counters: bool,
    air: CString,
    dump: Option<CString>,
}

pub(crate) struct Buffer<'a> {
    gpu: &'a Device,
    raw: Handle,
    map: *mut u32,
    len: usize,
}

pub(crate) struct Surface<'a> {
    buffer: Buffer<'a>,
    image: Image,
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
        if raw.is_null() {
            return None;
        }
        Some(Self {
            raw,
            offline: options.offline,
            report_counters: false,
            air: options.air.to_owned(),
            dump: options.dump.map(CStr::to_owned),
        })
    }

    pub fn kernel_us(&self) -> u64 {
        // SAFETY: The single submission thread owns this context.
        unsafe { pectin_gpu_kernel_us(self.raw) }
    }

    pub fn last_error(&self) -> u32 {
        // SAFETY: The single submission thread owns this context.
        unsafe { pectin_gpu_last_error(self.raw) }
    }

    pub fn buffer(&self, name: &CStr, words: usize) -> Result<Buffer<'_>, ()> {
        let bytes = u32::try_from(words)
            .ok()
            .and_then(|n| n.checked_mul(4))
            .filter(|&n| n > 0)
            .ok_or(())?;
        // SAFETY: The device is live, the name is borrowed only during
        // allocation and the returned buffer is owned until Buffer::drop.
        let raw = unsafe { mf_bo_create(self.raw, bytes, name.as_ptr()) };
        if raw.is_null() {
            return Err(());
        }
        // SAFETY: The native accessor verifies the mapped capacity.
        let map = unsafe { pectin_gpu_map(raw, bytes) };
        let buffer = Buffer {
            gpu: self,
            raw,
            map,
            len: words,
        };
        if map.is_null() || !map.is_aligned() {
            return Err(());
        }
        Ok(buffer)
    }

    pub fn raster(&self, name: &CStr, width: u32, height: u32) -> Result<Surface<'_>, ()> {
        let buffer = self.buffer(name, width.checked_mul(height).ok_or(())? as usize)?;
        let mut image = Image::default();
        // SAFETY: The checked allocation covers every row and image borrows
        // this same BO until the owning surface is dropped.
        unsafe {
            mf_surface_init_raster(
                &mut image,
                buffer.raw,
                0,
                width,
                height,
                width * 4,
                Format::Bgra as u32,
            )
        };
        Ok(Surface { buffer, image })
    }

    pub fn tiled(&self, name: &CStr, format: Format) -> Result<Surface<'_>, ()> {
        let [w, h] = workload::TEXTURE;
        let bytes = mf_surface_uif_size_fmt(w, h, format as u32);
        let buffer = self.buffer(name, bytes.div_ceil(4) as usize)?;
        let mut image = Image::default();
        // SAFETY: The same dimensions and format determined the BO size.
        unsafe { mf_surface_init_uif(&mut image, buffer.raw, 0, w, h, format as u32) };
        Ok(Surface { buffer, image })
    }

    pub fn transfer(&self, input: &Surface<'_>, output: &mut Surface<'_>) -> Option<bool> {
        let mut tfu = Transfer::default();
        // SAFETY: Both descriptors own their BOs, the output is exclusive,
        // and the encoder rejects incompatible dimensions and layouts.
        if !unsafe { mf_tfu_raster_to_uif(self.raw, &input.image, &output.image, &mut tfu) } {
            return None;
        }
        let tiling = if output.image.tiling == 2 {
            "UIF_XOR"
        } else {
            "UIF_NO_XOR"
        };
        println!(
            "         {tiling}, padded height {} UIF blocks: icfg=0x{:08x} iis={} ios=0x{:08x} ioc=0x{:08x}",
            output.image.padded_height, tfu.icfg, tfu.iis, tfu.ios, tfu.ioc
        );
        // SAFETY: The synchronous call completes all accesses to these two
        // live BOs before the caller can untile the result or destroy them.
        Some(
            timed(Some(c"TFU"), || unsafe {
                pectin_gpu_submit_tfu(self.raw, &tfu)
            })
            .0,
        )
    }

    pub fn pipeline(&self, shader: Shader) -> Option<Pipeline<'_>> {
        // SAFETY: The device is live and compile takes both new NIR trees.
        unsafe {
            let (vs, fs, components) = nir::render(self.raw, shader);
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
            let vs = pectin_gpu_deserialize(self.raw, vertex.as_ptr(), vertex.len());
            let fs = pectin_gpu_deserialize(self.raw, fragment.as_ptr(), fragment.len());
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
                self.raw,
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
        let color = target.color.map_or(null(), |s| &s.image);
        let clear = target.clear.as_ref().map_or(null(), |c| c.as_ptr());
        let depth = target.depth.map_or(null(), |s| &s.image);
        if color.is_null() && depth.is_null() {
            return None;
        }
        let format = target.depth_format.map_or(0, |f| f as u32);
        // SAFETY: The target borrows every supplied surface for the job's
        // lifetime. Clear values are copied on entry and the job never moves.
        let raw = unsafe { pectin_gpu_begin(self.raw, color, clear, depth, format, target.store) };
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
            pectin_gpu_compute_compile(self.raw, nir::compute(self.raw, kernel), &mut shared)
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
        unsafe { pectin_gpu_close(self.raw, self.report_counters) }
    }
}

impl Buffer<'_> {
    pub fn words_mut(&mut self) -> &mut [u32] {
        // SAFETY: The allocator supplies initialized, aligned storage of
        // checked capacity. The unique borrow excludes descriptors retaining
        // this buffer. No GPU work remains in flight between calls.
        unsafe { core::slice::from_raw_parts_mut(self.map, self.len) }
    }

    pub fn word(&self, index: usize) -> u32 {
        assert!(index < self.len);
        // SAFETY: This is a bounded scalar copy from the same checked map.
        // No reference into GPU-writable storage escapes across a submission.
        unsafe { self.map.add(index).read() }
    }

    pub fn floats(&mut self, values: &[f32]) {
        for (dst, src) in self.words_mut()[..values.len()].iter_mut().zip(values) {
            *dst = src.to_bits();
        }
    }
}

impl Drop for Buffer<'_> {
    fn drop(&mut self) {
        // SAFETY: Release the unique live BO after every job borrowing it.
        unsafe { mf_bo_destroy(self.gpu.raw, self.raw) }
    }
}

impl Surface<'_> {
    pub fn words_mut(&mut self) -> &mut [u32] {
        self.buffer.words_mut()
    }

    pub fn word(&self, index: usize) -> u32 {
        self.buffer.word(index)
    }

    pub fn tile(&mut self, linear: &mut [u32], store: bool) {
        assert_ne!(self.image.tiling, 0);
        assert_eq!(self.image.format, Format::Bgra as u32);
        assert_eq!(
            linear.len(),
            (self.image.width * self.image.height) as usize
        );
        // SAFETY: The allocated UIF image and the distinct raster have
        // matching dimensions and four-byte elements. Mesa retains neither.
        unsafe { pectin_gpu_tile(&self.image, linear.as_mut_ptr(), store) }
    }
}

impl Drop for Pipeline<'_> {
    fn drop(&mut self) {
        // SAFETY: Every draw and job borrows the owned pipeline.
        unsafe { pectin_gpu_pipeline_destroy(self.gpu.raw, self.raw) }
    }
}

impl<'a> Job<'a> {
    fn draw(&mut self, draw: &Draw<'a>) -> bool {
        let end = u64::from(draw.first) + u64::from(draw.count);
        if let Some(index) = &draw.index {
            let bytes = if index.wide { 4 } else { 2 };
            if end * bytes > u64::from(index.bytes) || index.bytes as usize > index.buffer.len * 4 {
                return false;
            }
        } else if end.saturating_mul(draw.stride.into()) > draw.vertices.len as u64 * 4 {
            return false;
        }
        // SAFETY: These setters copy scalar state into one native mf_draw.
        // All referenced pipeline and buffer owners are borrowed for 'a, so
        // their mappings outlive validation, submission and job destruction.
        unsafe {
            pectin_gpu_draw_init(
                self.raw,
                draw.pipe.raw,
                draw.vertices.raw,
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
                    &texture.image,
                    draw.linear,
                    draw.uniform.map_or(null_mut(), |u| u.raw),
                );
            }
            if let Some(index) = &draw.index {
                pectin_gpu_draw_index(
                    self.raw,
                    index.buffer.raw,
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
            (Kernel::VecAdd, Some((c, u))) if c.len == a.len && u.len >= 4 => (c.raw, u.raw),
            (Kernel::Shared, None) => (null_mut(), null_mut()),
            _ => return (false, 0),
        };
        if a.len != b.len || !a.len.is_multiple_of(nir::GROUP_SIZE as usize) {
            return (false, 0);
        }
        let groups = a.len as u32 / nir::GROUP_SIZE;
        // SAFETY: The shader's group count fits every bound SSBO. The
        // optional UBO has at least 16 bytes and all BOs remain live until
        // this synchronous dispatch finishes and cache maintenance completes.
        timed((!self.gpu.offline).then_some(phase), || unsafe {
            pectin_gpu_dispatch(self.gpu.raw, self.raw, groups, a.raw, b.raw, c, uniform)
        })
    }
}

impl Drop for Compute<'_> {
    fn drop(&mut self) {
        // SAFETY: No dispatch outlives the pipeline that it borrows.
        unsafe { pectin_gpu_compute_destroy(self.gpu.raw, self.raw) }
    }
}
