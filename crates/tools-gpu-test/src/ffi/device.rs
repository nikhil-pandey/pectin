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
    workload::{self, Target},
};
use core::ffi::{CStr, c_char, c_void};
use core::ptr::{null, null_mut};
use pectin_graphics_v3d::diagnostic::{self as v3d, Context, Draw, Image};
pub(crate) use pectin_graphics_v3d::diagnostic::{Buffer, Pipeline, Surface};
use std::ffi::CString;

pub(super) type Handle = *mut c_void;

#[derive(Clone, Copy)]
#[repr(u32)]
pub(crate) enum Format {
    Bgra = v3d::BGRA8_UNORM,
    Depth = v3d::D32F,
    DepthStencil = v3d::D24S8,
}

// SAFETY: gpu_test_abi.c lends native device storage, checks the surface
// layout and validates the command records without retaining them.
// gpu_nir_abi.c implements deserialization with the pinned Mesa version.
unsafe extern "C" {
    fn pectin_gpu_open(offline: bool, log: *mut Handle) -> Handle;
    fn pectin_gpu_close(device: Handle, counters: bool);
    fn pectin_gpu_kernel_us(device: Handle) -> u64;
    fn pectin_gpu_last_error(device: Handle) -> u32;
    fn pectin_gpu_tile(uif: *const Image, linear: *mut u32, store: bool);
    fn pectin_gpu_deserialize(device: Handle, bytes: *const u8, size: usize) -> Handle;
    fn ralloc_free(data: Handle);
    fn pectin_gpu_validate(
        job: *const c_void,
        submit: *const c_void,
        name: *const c_char,
        dir: *const c_char,
    ) -> bool;
}

pub(crate) struct Device {
    context: Context,
    pub offline: bool,
    pub(super) report_counters: bool,
    air: CString,
    dump: Option<CString>,
}

pub(crate) struct Compute<'a> {
    gpu: &'a Device,
    pipeline: v3d::Compute<'a>,
    pub shared: u32,
    kernel: Kernel,
}

pub(crate) struct Job<'a> {
    gpu: &'a Device,
    encoded: v3d::Job<'a>,
}

impl Device {
    /// # Safety
    /// Called once on the main thread. The optional MFAP payload must be
    /// trusted NIR from the matching test_air2nir build.
    pub(super) unsafe fn open(options: &Options<'_>) -> Option<Self> {
        let mut log = null_mut();
        // SAFETY: The caller serializes the process-wide signal probe and
        // starts the watchdog once. Success transfers a new context to us.
        let raw = unsafe { pectin_gpu_open(options.offline, &mut log) };
        // SAFETY: pectin_gpu_open returns the device at the start of the
        // owned context and lends stdout for its lifetime. All jobs are synchronous.
        let context = unsafe { Context::from_raw(raw, log) }?;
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
        // SAFETY: V3D consumes both roots and copies the two attributes.
        unsafe {
            self.context.compile(
                [vs, fs],
                components,
                shader == Shader::Depth,
                u32::from(shader == Shader::SampleDepth),
            )
        }
    }

    pub fn encode<'a>(
        &'a self,
        name: &CStr,
        target: Target<'a>,
        draws: &[Draw<'a>],
    ) -> Option<Job<'a>> {
        // SAFETY: The fixed workloads use matching layouts and retain
        // every resource on this device for the encoded job's lifetime.
        let encoded = unsafe {
            self.context.encode(
                target.color,
                target.clear.as_ref(),
                target.depth,
                target.depth_format.map_or(0, |f| f as u32),
                target.store,
                draws,
            )
        }?;
        let (job, submit) = encoded.descriptors();
        let dir = self.dump.as_ref().map_or(null(), |dir| dir.as_ptr());
        // SAFETY: The native decoder borrows the stationary command
        // descriptors and paths only until validation and any CLIF dump finish.
        let valid = unsafe { pectin_gpu_validate(job, submit, name.as_ptr(), dir) };
        valid.then_some(Job { gpu: self, encoded })
    }

    pub fn compute(&self, kernel: Kernel) -> Option<Compute<'_>> {
        // SAFETY: V3D consumes this device's newly constructed compute NIR.
        let pipeline = unsafe {
            self.context
                .compute(nir::compute(self.context.as_ptr(), kernel))
        }?;
        Some(Compute {
            gpu: self,
            shared: pipeline.shared,
            pipeline,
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

impl Job<'_> {
    pub fn submit(&self, phase: &'static CStr) -> bool {
        // SAFETY: Only a validated job reaches this call. Backend submission
        // synchronizes CPU and GPU accesses before returning.
        let (ok, wall) = timed(Some(phase), || unsafe { self.encoded.submit() });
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
        self.encoded.tiles(state)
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
        match (self.kernel, add) {
            (Kernel::VecAdd, Some((c, u)))
                if c.word_count() == a.word_count() && u.word_count() >= 4 => {}
            (Kernel::Shared, None) => {}
            _ => return (false, 0),
        }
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
            self.pipeline.dispatch(groups, a, b, add)
        })
    }
}
