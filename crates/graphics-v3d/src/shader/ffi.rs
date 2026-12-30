//! Public shader entry points from graphics/v3d/mfv3d.h. Native callers
//! transfer NIR roots and retain the resulting shader records until destroy.
#![allow(
    unsafe_code,
    reason = "mfv3d.h transfer of NIR roots, compiled programs and mapped buffers"
)]

use super::cache::{self, Digest};
use super::mesa::{Compiler, fprintf, ralloc_free};
use super::nir::Nir;
use super::sys;
use super::{
    BaseKey, ComputePipeline, Inputs, Key, RenderPipeline, Samples, Shader, Stage, Target, Targets,
    Vpm,
};
use crate::abi::Device;
use crate::device_ffi::{allocate_buffer, release_buffer};
use core::ffi::{CStr, c_char, c_void};
use core::mem::{ManuallyDrop, take};
use core::ptr::null_mut;
use core::slice;

type Ptr = *mut c_void;
const NO_PREDICTION: Option<fn(&Inputs)> = None;

// SAFETY: Mesa's v3d_compiler.h and the matching wrappers in mfv3d_shader_abi.c.
// Each program data pointer must match its compiled stage and stay live
// during the call. The VPM and local-size outputs are caller-owned.
unsafe extern "C" {
    fn v3d_compute_vpm_config(
        info: Ptr,
        cs: Ptr,
        vs: Ptr,
        gs_bin: Ptr,
        gs: Ptr,
        bin: *mut Vpm,
        render: *mut Vpm,
    ) -> bool;
    fn pectin_v3d_inputs(data: Ptr, stage: i32, slots: *mut u8) -> u32;
    fn pectin_v3d_uses_pid(data: Ptr) -> bool;
    fn pectin_v3d_sample_rate(data: Ptr) -> bool;
    fn pectin_v3d_spill(data: Ptr) -> u32;
    fn pectin_v3d_qpus(info: Ptr) -> u32;
    fn pectin_v3d_local_size(data: Ptr, local: *mut u32) -> u32;
}

/// # Safety
/// The device is live and shader uniquely owns its non-null resources.
/// No submission may still use those resources.
unsafe fn destroy(dev: *mut Device, shader: &mut Shader) {
    let owned = take(shader);
    // SAFETY: Both native destructors accept null and release the original
    // allocations. The cleared record no longer carries either pointer.
    unsafe {
        release_buffer(dev, owned.bo);
        ralloc_free(owned.prog_data);
    }
}

/// # Safety
/// Supply the live device and its exclusive initialized render pipeline
/// after its final GPU use. Keep any lender alive until release.
pub unsafe fn release_render_pipeline(device: Ptr, pipeline: Ptr) {
    // SAFETY: The caller transfers ownership of this retired pipeline.
    unsafe { destroy_pipeline(device.cast(), &mut *pipeline.cast()) };
}

/// # Safety
/// Supply an exclusive initialized pipeline and its live device, after GPU
/// use ends. Any borrowed pair must remain owned by its lender.
// SAFETY: Unique render destructor with mfv3d.h's ABI.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_pipeline_destroy(dev: *mut Device, out: *mut RenderPipeline) {
    // SAFETY: The caller returns the exclusive initialized pipeline.
    unsafe { destroy_pipeline(dev, &mut *out) }
}

/// # Safety
/// Return an exclusive live pipeline after GPU use. Keep any lender alive.
pub(crate) unsafe fn destroy_pipeline(dev: *mut Device, p: &mut RenderPipeline) {
    // SAFETY: The exclusive record owns each non-null resource exactly once
    // except for the borrowed vertex pair, which is detached before release.
    unsafe {
        if p.vs_borrowed {
            p.cs = Shader::default();
            p.vs = Shader::default();
            p.vs_borrowed = false;
        }
        for shader in [&mut p.cs, &mut p.vs, &mut p.fs, &mut p.gs_bin, &mut p.gs] {
            destroy(dev, shader);
        }
        p.has_gs = false;
        release_buffer(dev, take(&mut p.spill_bo));
    }
}

/// # Safety
/// The data must be a live fragment or geometry program of the given stage.
unsafe fn slots(data: Ptr, stage: Stage) -> Option<Inputs> {
    if data.is_null() {
        return None;
    }
    let mut inputs = Inputs {
        valid: true,
        n: 0,
        slots: [0; 64],
    };
    // SAFETY: The bridge copies exactly 64 slot bytes for either legal stage.
    inputs.n = unsafe { pectin_v3d_inputs(data, stage.mesa_stage(), inputs.slots.as_mut_ptr()) };
    (inputs.n <= 64).then_some(inputs)
}

struct Pipeline<'a> {
    compiler: Compiler<'a>,
    out: &'a mut RenderPipeline,
}

impl<'a> Pipeline<'a> {
    /// # Safety
    /// Lend a device, optional FILE, and a disjoint exclusive initialized
    /// pipeline for this operation. Every populated stage is live and
    /// belongs to dev. Only the vertex pair may be borrowed.
    unsafe fn open(dev: *mut Device, log: Ptr, out: *mut RenderPipeline) -> Self {
        // SAFETY: These borrows are bounded by the caller's operation.
        unsafe {
            Self {
                compiler: Compiler::new(dev, log),
                out: &mut *out,
            }
        }
    }

    fn destroy(&mut self) {
        // SAFETY: open establishes unique pipeline ownership. Borrowed
        // shaders are detached by the destructor.
        unsafe { destroy_pipeline(self.compiler.device(), self.out) }
    }

    fn finish(&mut self) -> bool {
        let p = &mut self.out;
        let mut bin = Vpm::default();
        let mut render = Vpm::default();
        let dev = self.compiler.device();
        let (gs_bin, gs) = if p.has_gs {
            (p.gs_bin.prog_data, p.gs.prog_data)
        } else {
            (null_mut(), null_mut())
        };
        // SAFETY: Each successful compilation or explicit transfer provides
        // the required stage. Mesa writes two disjoint VPM records.
        if !unsafe {
            v3d_compute_vpm_config(
                (*dev).devinfo,
                p.cs.prog_data,
                p.vs.prog_data,
                gs_bin,
                gs,
                &mut bin,
                &mut render,
            )
        } {
            self.compiler.message(c"v3d_compute_vpm_config failed\n");
            return false;
        }
        p.configure(bin, render);
        let spill = [&p.cs, &p.vs, &p.fs, &p.gs_bin, &p.gs]
            .into_iter()
            .filter(|s| !s.prog_data.is_null())
            .map(|s| {
                // SAFETY: Every compiled stage starts with v3d_prog_data.
                unsafe { pectin_v3d_spill(s.prog_data) }
            })
            .max()
            .unwrap_or(0);
        if spill > 0 {
            // SAFETY: The live device owns its info. TIDX addresses four
            // slots per QPU and the GPU alone accesses the new scratch BO.
            unsafe {
                let count = pectin_v3d_qpus((*dev).devinfo);
                let size = 4u32.wrapping_mul(count).wrapping_mul(spill);
                p.spill_bo = allocate_buffer(dev, size, c"spill".as_ptr(), false);
            }
            if p.spill_bo.is_null() {
                return false;
            }
            p.spill_size_per_thread = spill;
        }
        true
    }

    fn complete(&mut self, compiled: bool) -> bool {
        if compiled && self.finish() {
            true
        } else {
            self.destroy();
            false
        }
    }

    fn fragment(
        &mut self,
        mut fs: Nir,
        targets: &Targets<'_>,
        samples: &Samples,
        predict: Option<impl FnOnce(&Inputs)>,
    ) -> bool {
        self.out.blend_enable = targets.blend;
        self.out.rt_uint = targets.mode != Target::Rgba;
        let key = fs.fragment(&self.compiler, targets, samples);
        if let Some(predict) = predict
            && key.clip == 0
        {
            predict(&fs.predict(&key));
        }
        if !self
            .compiler
            .compile(Stage::Fragment, fs, Key::Fragment(key), &mut self.out.fs)
        {
            self.destroy();
            return false;
        }
        self.out.msaa = samples.msaa;
        // SAFETY: The successful FS compilation supplied a live FS program.
        unsafe {
            let data = self.out.fs.prog_data;
            self.out.sample_rate = samples.msaa && pectin_v3d_sample_rate(data);
            if sys::enabled(c"MF_DUMP_NIR")
                && let Some(inputs) = slots(data, Stage::Fragment)
            {
                for (i, &slot) in inputs.slots.iter().take(inputs.n as usize).enumerate() {
                    // The process lends stderr for the two unsigned arguments.
                    fprintf(
                        crate::device_ffi::STDERR,
                        c"fs input %u: slot 0x%x\n".as_ptr(),
                        i as u32,
                        u32::from(slot),
                    );
                }
            }
        }
        true
    }

    fn vertex(&mut self, vs: Nir, mask: u32) -> bool {
        // SAFETY: The pipeline borrows or owns its compiled fragment stage.
        let Some(inputs) = (unsafe { slots(self.out.fs.prog_data, Stage::Fragment) }) else {
            return false;
        };
        let key = Key::vertex(
            mask,
            false,
            true,
            vs.point_size(),
            &inputs.slots[..inputs.n as usize],
        );
        self.compiler
            .compile(Stage::Vertex, vs, key, &mut self.out.vs)
    }

    fn vertices(&mut self, mut vs: Nir, mask: u32) -> bool {
        vs.stored(&self.compiler, Nir::render);
        let ok = vs
            .duplicate()
            .is_some_and(|bin| coordinate(&self.compiler, bin, mask, &mut self.out.cs))
            && self.vertex(vs, mask);
        self.complete(ok)
    }

    fn layered(&mut self, mut vs: Nir, prim: u8) -> bool {
        let data = self.out.fs.prog_data;
        // SAFETY: The declared FS stage, if present, has live fragment data.
        let Some(inputs) = (unsafe { slots(data, Stage::Fragment) }) else {
            self.compiler
                .message(c"layered vertex stage: no fragment stage\n");
            return false;
        };
        // SAFETY: slots required the live fragment program above.
        if unsafe { pectin_v3d_uses_pid(data) } {
            self.compiler.message(c"layered vertex stage: [[primitive_id]] with [[render_target_array_index]] is not supported (the layer geometry shader does not pass it)\n");
            return false;
        }
        let gs = match vs.geometry(prim) {
            Ok(shader) => shader,
            Err(error) => {
                self.compiler.message(error);
                return false;
            }
        };
        let Some(gs_bin) = gs.duplicate() else {
            return false;
        };
        let point_size = vs.point_size();
        let key = Key::geometry(false, point_size, &inputs.slots[..inputs.n as usize]);
        if !self
            .compiler
            .compile(Stage::Geometry, gs, key, &mut self.out.gs)
            || !self.compiler.compile(
                Stage::GeometryBin,
                gs_bin,
                Key::geometry(true, point_size, &[]),
                &mut self.out.gs_bin,
            )
        {
            return false;
        }
        // SAFETY: Both successful GS compilations own their stage data.
        let (Some(bin), Some(render)) = (unsafe {
            (
                slots(self.out.gs_bin.prog_data, Stage::GeometryBin),
                slots(self.out.gs.prog_data, Stage::Geometry),
            )
        }) else {
            return false;
        };
        let ck = Key::vertex(0, true, false, point_size, &bin.slots[..bin.n as usize]);
        let vk = Key::vertex(
            0,
            false,
            false,
            point_size,
            &render.slots[..render.n as usize],
        );
        let ok = vs.duplicate().is_some_and(|cloned| {
            self.compiler
                .compile(Stage::Coordinate, cloned, ck, &mut self.out.cs)
        });
        self.out.cs.is_coord = true;
        let ok = ok
            && self
                .compiler
                .compile(Stage::Vertex, vs, vk, &mut self.out.vs);
        self.out.has_gs = true;
        self.out.gs_prim = prim;
        self.complete(ok)
    }
}

fn coordinate(compiler: &Compiler<'_>, bin: Nir, mask: u32, out: &mut Shader) -> bool {
    let key = Key::vertex(mask, true, true, bin.point_size(), &[]);
    let ok = compiler.compile(Stage::Coordinate, bin, key, out);
    out.is_coord = true;
    ok
}

/// # Safety
/// Supply a live device, optional FILE, a transferred fragment root and
/// optionally a transferred vertex root. Lend readable attribute bytes and
/// sample parameters if present and disjoint output storage. The prediction
/// runs synchronously before the fragment program is compiled.
#[allow(
    clippy::too_many_arguments,
    reason = "shared mfv3d.h pipeline argument list"
)]
unsafe fn compile(
    dev: *mut Device,
    vs: Ptr,
    fs: Ptr,
    count: u32,
    attrs: *const u8,
    targets: Targets<'_>,
    samples: *const Samples,
    predict: Option<impl FnOnce(&Inputs)>,
    out: *mut RenderPipeline,
    log: Ptr,
) -> bool {
    // SAFETY: Both roots transfer on entry. Zero initialization is valid
    // for all native fields and leaves the unused shader slots unowned.
    let (vs, fs, mut pipeline) = unsafe {
        out.write_bytes(0, 1);
        (Nir::take(vs), Nir::take(fs), Pipeline::open(dev, log, out))
    };
    let Some(fs) = fs else { return false };
    pipeline.out.num_vattrs = count;
    if count != 0 {
        let n = count.min(16) as usize;
        // SAFETY: The caller provides the first min(count, 16) bytes.
        pipeline.out.vattr_components[..n]
            .copy_from_slice(unsafe { slice::from_raw_parts(attrs, n) });
    }
    let defaults = Samples::default();
    // SAFETY: A non-null sample pointer borrows the initialized mf_fs_ms.
    let samples = unsafe { samples.as_ref() }.unwrap_or(&defaults);
    pipeline.fragment(fs, &targets, samples, predict)
        && vs.is_none_or(|vs| pipeline.vertices(vs, targets.mask))
}

/// # Safety
/// formats provides min(n,8) initialized mf_format values when n is nonzero.
unsafe fn targets<'a>(formats: *const u32, n: u32, mask: u32) -> Targets<'a> {
    // SAFETY: Zero targets takes no pointer. Other lists are capped at eight.
    let formats = if n == 0 {
        &[]
    } else {
        // SAFETY: The nonempty native array holds the requested prefix.
        unsafe { slice::from_raw_parts(formats, n.min(8) as usize) }
    };
    Targets {
        formats,
        mask,
        depth_only: n == 0,
        ..Targets::default()
    }
}

/// # Safety
/// Transfer the two diagnostic NIR roots and lend this device, writable
/// output and log until compilation completes. Both roots are consumed.
#[cfg(feature = "diagnostic")]
pub(crate) unsafe fn compile_diagnostic(
    dev: *mut Device,
    [vs, fs]: [Ptr; 2],
    components: &[u8; 2],
    depth_only: bool,
    mask: u32,
    out: *mut RenderPipeline,
    log: Ptr,
) -> bool {
    // The two diagnostic pipeline variants differ only in these fields.
    let targets = Targets {
        depth_only,
        mask,
        ..Targets::default()
    };
    // SAFETY: The diagnostic's two attributes and both roots are live.
    // Neither compilation form uses sample state or a prediction callback.
    unsafe {
        compile(
            dev,
            vs,
            fs,
            2,
            components.as_ptr(),
            targets,
            null_mut(),
            NO_PREDICTION,
            out,
            log,
        )
    }
}

/// # Safety
/// Transfer both live NIR roots and supply a live mf_device and exclusive
/// output slot. Both roots are consumed, including on compilation failure.
/// Retain a successful pipeline until its final use by the device.
pub unsafe fn compile_compositor(
    dev: *mut c_void,
    [vs, fs]: [*mut c_void; 2],
    components: &[u8; 3],
    target: crate::compositor::PipelineTarget,
    out: *mut c_void,
) -> Option<u32> {
    use crate::compositor::PipelineTarget;
    let mut targets = Targets::default();
    match target {
        PipelineTarget::Color => {}
        PipelineTarget::Blend => targets.blend = true,
        PipelineTarget::Xr10 => targets.mode = Target::Unsigned,
        PipelineTarget::Xr10TwoPlane => targets.mode = Target::Xr10,
        // The copy shader writes the same 16-bit floats to both targets.
        // The tile buffer converts the second store to eight bits.
        PipelineTarget::OnePass => targets.formats = &[crate::job::format::RGBA16F; 2],
    }
    let out = out.cast::<RenderPipeline>();
    // SAFETY: The compositor lends three attributes and an exclusive slot.
    // These pipelines need no sample state, prediction callback or compiler log.
    let ok = unsafe {
        compile(
            dev.cast(),
            vs,
            fs,
            3,
            components.as_ptr(),
            targets,
            null_mut(),
            NO_PREDICTION,
            out,
            null_mut(),
        )
    };
    // SAFETY: Only a successful compile provides the fragment instruction count.
    ok.then(|| unsafe { (*out).fs.qpu_count })
}

macro_rules! render_export {
    ($name:ident, $($param:ident : $ty:ty),* => $targets:expr) => {
        /// # Safety
        /// Follow compile's transfer and device contract. Both shaders are
        /// consumed. Pass readable attribute and format arrays for their counts.
        // SAFETY: Unique mfv3d.h render entry point with the declared arguments.
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(dev: *mut Device, vs: Ptr, fs: Ptr, count: u32, attrs: *const u8,
            $($param:$ty,)* out: *mut RenderPipeline, log: Ptr) -> bool {
            // SAFETY: Array lengths and transferred roots come directly from
            // the native caller. These forms have no prediction callback.
            unsafe { compile(dev, vs, fs, count, attrs, $targets, null_mut(), NO_PREDICTION, out, log) }
        }
    };
}

render_export!(mf_pipeline_compile, swap: bool, blend: bool =>
    Targets { swap, blend, ..Targets::default() });
#[cfg(any(not(feature = "hosted"), feature = "compiler-test"))]
render_export!(mf_pipeline_compile_3d, swap: bool, blend: bool, depth_only: bool, mask: u32 =>
    Targets { swap, blend, depth_only, mask, ..Targets::default() });

/// A fragment root and the private target storage lent by mfcs_render.h.
/// Only the NIR root is transferred. The compiler owns the stage output.
#[repr(C)]
pub struct Fragment {
    dev: Ptr,
    fs: Ptr,
    attrs: *const u8,
    formats: *const u32,
    samples: *const Samples,
    out: *mut RenderPipeline,
    log: Ptr,
    count: u32,
    n: u32,
    mask: u32,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Fragment>() == 72 && align_of::<Fragment>() == 8);
    assert!(offset_of!(Fragment, dev) == 0 && offset_of!(Fragment, fs) == 8);
    assert!(offset_of!(Fragment, attrs) == 16 && offset_of!(Fragment, formats) == 24);
    assert!(offset_of!(Fragment, samples) == 32 && offset_of!(Fragment, out) == 40);
    assert!(offset_of!(Fragment, log) == 48 && offset_of!(Fragment, count) == 56);
    assert!(offset_of!(Fragment, n) == 60 && offset_of!(Fragment, mask) == 64);
};

impl Fragment {
    /// # Safety
    /// Transfer the private FS exactly once. Lend a live device, optional
    /// log, sample state, min(count, 16) attribute bytes, min(n, 8) formats
    /// and an exclusive pipeline slot. The prediction may start workers
    /// with independent storage but must not touch that slot.
    pub unsafe fn compile(self, predict: Option<impl FnOnce(&Inputs)>) -> bool {
        // SAFETY: The descriptor borrows live fields through this call.
        // compile consumes the transferred fragment on every return path.
        unsafe {
            compile(
                self.dev.cast(),
                null_mut(),
                self.fs,
                self.count,
                self.attrs,
                targets(self.formats, self.n, self.mask),
                self.samples,
                predict,
                self.out,
                self.log,
            )
        }
    }
}

/// # Safety
/// Follow compile's contract for the transferred fragment shader, callback
/// and output. The formats array supplies min(n,8) values if n is nonzero.
// SAFETY: The standalone command-list fixture retains the original mfv3d.h call.
#[cfg(feature = "prepared-test")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_pipeline_compile_fs_targets_cb(
    dev: *mut Device,
    fs: Ptr,
    count: u32,
    attrs: *const u8,
    formats: *const u32,
    n: u32,
    mask: u32,
    samples: *const Samples,
    callback: Option<unsafe extern "C" fn(Ptr, *const Inputs)>,
    ctx: Ptr,
    out: *mut RenderPipeline,
    log: Ptr,
) -> bool {
    let predict = callback.map(|cb| {
        move |input: &Inputs| {
            // SAFETY: The caller guarantees a live matching callback and context.
            unsafe { cb(ctx, input) }
        }
    });
    // SAFETY: All caller borrows last through this synchronous fragment compile.
    unsafe {
        compile(
            dev,
            null_mut(),
            fs,
            count,
            attrs,
            targets(formats, n, mask),
            samples,
            predict,
            out,
            log,
        )
    }
}

/// # Safety
/// Transfer a private fragment root and lend the target arrays and output.
// SAFETY: Unique simple fragment compiler declared by mfv3d.h.
#[cfg(feature = "prepared-test")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_pipeline_compile_fs_targets(
    dev: *mut Device,
    fs: Ptr,
    count: u32,
    attrs: *const u8,
    formats: *const u32,
    n: u32,
    mask: u32,
    out: *mut RenderPipeline,
    log: Ptr,
) -> bool {
    // SAFETY: The default single-sample form supplies no callback.
    unsafe {
        compile(
            dev,
            null_mut(),
            fs,
            count,
            attrs,
            targets(formats, n, mask),
            null_mut(),
            NO_PREDICTION,
            out,
            log,
        )
    }
}

/// # Safety
/// Lend the exclusive FS-only pipeline, its device and an optional FILE.
/// Transfer the prepared VS root including its layer varying.
// SAFETY: Unique layered compiler declared by mfv3d.h.
#[cfg(feature = "prepared-test")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_pipeline_compile_layered_vertex(
    dev: *mut Device,
    vs: Ptr,
    prim: u8,
    out: *mut RenderPipeline,
    log: Ptr,
) -> bool {
    // SAFETY: The standalone command-list fixture lends the device and
    // supplies the same exclusive shader inputs as the renderer.
    unsafe { compile_layered(dev, vs, prim, out, log) }
}

/// # Safety
/// Lend the exclusive FS-only pipeline, its device and an optional FILE.
/// Transfer the prepared VS root including its layer varying.
unsafe fn compile_layered(
    dev: *mut Device,
    vs: Ptr,
    prim: u8,
    out: *mut RenderPipeline,
    log: Ptr,
) -> bool {
    // SAFETY: The transferred root is independent of the initialized pipeline.
    unsafe { Nir::take(vs).is_some_and(|vs| Pipeline::open(dev, log, out).layered(vs, prim)) }
}

/// # Safety
/// Lend the exclusive FS-only pipeline, device and optional log, and
/// transfer a valid unprepared vertex shader.
// SAFETY: Unique staged vertex compiler declared by mfv3d.h.
#[cfg(feature = "prepared-test")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_pipeline_compile_vs_stage(
    dev: *mut Device,
    vs: Ptr,
    out: *mut RenderPipeline,
    log: Ptr,
) -> bool {
    // SAFETY: The transferred root is independent of the initialized pipeline.
    unsafe { Nir::take(vs).is_some_and(|vs| Pipeline::open(dev, log, out).vertices(vs, 0)) }
}

/// # Safety
/// Lend a live device and exclusive VS root. Ownership stays with the caller.
// SAFETY: Unique mfv3d.h preparation entry point.
#[cfg(feature = "prepared-test")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_vs_prepare(dev: *mut Device, vs: Ptr) {
    // SAFETY: The standalone command-list fixture lends the device and
    // supplies the same exclusive shader inputs as the renderer.
    unsafe { prepare_vertex(dev, vs) }
}

/// # Safety
/// Lend a live device and exclusive VS root. Ownership stays with the caller.
unsafe fn prepare_vertex(dev: *mut Device, vs: Ptr) {
    // SAFETY: ManuallyDrop preserves the caller's ralloc ownership.
    unsafe {
        if let Some(vs) = Nir::take(vs) {
            ManuallyDrop::new(vs).stored(&Compiler::new(dev, null_mut()), Nir::render);
        }
    }
}

/// # Safety
/// Transfer an exclusive prepared VS clone and lend its device, optional
/// FILE and disjoint writable shader output.
unsafe fn compile_coordinate(dev: *mut Device, vs: Ptr, out: *mut Shader, log: Ptr) -> bool {
    // SAFETY: Initialize before borrowing. Destroy any partially compiled resources.
    unsafe {
        out.write_bytes(0, 1);
        let Some(bin) = Nir::take(vs) else {
            return false;
        };
        let ok = coordinate(&Compiler::new(dev, log), bin, 0, &mut *out);
        if !ok {
            destroy(dev, &mut *out);
        }
        ok
    }
}

/// # Safety
/// Transfer the prepared VS, lend its device, optional FILE, disjoint
/// writable shader output, and initialized predicted slots.
unsafe fn compile_predicted_vertex(
    dev: *mut Device,
    vs: Ptr,
    inputs: *const Inputs,
    out: *mut Shader,
    log: Ptr,
) -> bool {
    // SAFETY: Initialize before borrowing. The slot view verifies its count.
    unsafe {
        out.write_bytes(0, 1);
        let Some(vs) = Nir::take(vs) else {
            return false;
        };
        let Some(slots) = (*inputs).as_slice() else {
            return false;
        };
        let key = Key::vertex(0, false, true, vs.point_size(), slots);
        let ok = Compiler::new(dev, log).compile(Stage::Vertex, vs, key, &mut *out);
        if !ok {
            destroy(dev, &mut *out);
        }
        ok
    }
}

/// A private clone and disjoint output owned by a single worker. A null
/// prediction selects the coordinate shader.
#[repr(C)]
pub struct VertexWork {
    dev: *mut Device,
    source: Ptr,
    prediction: *const Inputs,
    output: *mut Shader,
    log: Ptr,
    now: extern "C" fn() -> u64,
    ok: bool,
    elapsed: u64,
}

/// The compile job owns the slots, including when compilation is serial.
#[repr(C)]
pub struct VertexStages {
    dev: *mut Device,
    source: *mut Ptr,
    coordinate: *mut Shader,
    vertex: *mut Shader,
    out: *mut RenderPipeline,
    log: Ptr,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<VertexWork>() == 64 && align_of::<VertexWork>() == 8);
    assert!(offset_of!(VertexWork, dev) == 0 && offset_of!(VertexWork, source) == 8);
    assert!(offset_of!(VertexWork, prediction) == 16 && offset_of!(VertexWork, output) == 24);
    assert!(offset_of!(VertexWork, log) == 32 && offset_of!(VertexWork, now) == 40);
    assert!(offset_of!(VertexWork, ok) == 48 && offset_of!(VertexWork, elapsed) == 56);
    assert!(size_of::<VertexStages>() == 48 && align_of::<VertexStages>() == 8);
    assert!(offset_of!(VertexStages, dev) == 0 && offset_of!(VertexStages, source) == 8);
    assert!(offset_of!(VertexStages, coordinate) == 16 && offset_of!(VertexStages, vertex) == 24);
    assert!(offset_of!(VertexStages, out) == 32 && offset_of!(VertexStages, log) == 40);
};

impl VertexWork {
    /// # Safety
    /// Take the private clone once. Lend a live device, optional log,
    /// initialized prediction when present and an exclusive shader output
    /// through the synchronous compile. Publish results only after joining.
    pub unsafe fn run(&mut self) -> bool {
        let start = (self.now)();
        // SAFETY: Both paths take the root and initialize the output even
        // on failure. The prediction belongs only to the vertex worker.
        self.ok = unsafe {
            if self.prediction.is_null() {
                compile_coordinate(self.dev, self.source, self.output, self.log)
            } else {
                compile_predicted_vertex(
                    self.dev,
                    self.source,
                    self.prediction,
                    self.output,
                    self.log,
                )
            }
        };
        self.source = null_mut();
        self.elapsed = (self.now)().wrapping_sub(start);
        self.ok
    }
}

impl VertexStages {
    /// # Safety
    /// Borrow the exclusive root and live device before starting workers.
    pub unsafe fn prepare(&self) {
        // SAFETY: The job retains the root until a later transfer or release.
        unsafe { prepare_vertex(self.dev, *self.source) }
    }

    /// # Safety
    /// Transfer the prepared vertex root with its layer varying and lend
    /// the live device, log and exclusive FS-only pipeline.
    pub unsafe fn layered(&self, primitive: u8) -> bool {
        // SAFETY: Layered compiles never start helper threads.
        unsafe { compile_layered(self.dev, *self.source, primitive, self.out, self.log) }
    }

    /// # Safety
    /// After joining the worker, return its unused exclusive output.
    pub unsafe fn discard_vertex(&self) {
        // SAFETY: The device owns this private, unsubmitted program.
        unsafe { destroy(self.dev, &mut *self.vertex) }
    }

    /// # Safety
    /// Return the unused exclusive coordinate output after completion.
    pub unsafe fn discard_coordinate(&self) {
        // SAFETY: The device owns this private, unsubmitted program.
        unsafe { destroy(self.dev, &mut *self.coordinate) }
    }

    /// # Safety
    /// Return exclusive ownership of the unconsumed vertex source.
    pub unsafe fn discard_source(&self) {
        // SAFETY: Both workers are done and the clones are independent.
        unsafe { ralloc_free(*self.source) }
    }

    /// # Safety
    /// Return the exclusive FS-only pipeline after joining both helpers.
    pub unsafe fn discard_pipeline(&self) {
        // SAFETY: The compiler retains its device and owns the output.
        unsafe { destroy_pipeline(self.dev, &mut *self.out) }
    }

    /// # Safety
    /// Lend disjoint initialized records, device and optional log, and
    /// transfer the coordinate program and prepared vertex root.
    pub unsafe fn compile(&self) -> bool {
        // SAFETY: Move the coordinate shader before finalizing the pipeline.
        unsafe {
            let mut p = Pipeline::open(self.dev, self.log, self.out);
            p.out.cs = take(&mut *self.coordinate);
            let ok = Nir::take(*self.source).is_some_and(|vs| p.vertex(vs, 0));
            p.complete(ok)
        }
    }

    /// # Safety
    /// Transfer the disjoint shader records to the exclusive FS-only
    /// pipeline and retain its device and log through finalization.
    pub unsafe fn finish(&self) -> bool {
        // SAFETY: Both workers have joined and their programs are compatible.
        unsafe {
            let mut p = Pipeline::open(self.dev, self.log, self.out);
            p.out.cs = take(&mut *self.coordinate);
            p.out.vs = take(&mut *self.vertex);
            p.complete(true)
        }
    }

    /// # Safety
    /// Lend a device, optional log and exclusive FS-only pipeline. The
    /// compatible lender must outlive all uses of the borrowed programs.
    pub unsafe fn borrow(&self, lender: *const c_void) -> bool {
        // SAFETY: The lender retains ownership. Set the flag before any
        // path that can invoke pipeline destruction.
        unsafe {
            let from = &*lender.cast::<RenderPipeline>();
            let mut p = Pipeline::open(self.dev, self.log, self.out);
            p.out.cs = from.cs;
            p.out.vs = from.vs;
            p.out.vs_borrowed = true;
            p.complete(true)
        }
    }
}

/// # Safety
/// Lend initialized FS-only and prediction records with live program data.
// SAFETY: Unique mfv3d.h input comparison.
#[cfg(feature = "compiler-test")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_pipeline_fs_inputs_equal(
    out: *const RenderPipeline,
    inputs: *const Inputs,
) -> bool {
    // SAFETY: The fixture lends the predicted inputs and live fragment.
    unsafe { inputs_equal(out.cast(), &*inputs) }
}

/// # Safety
/// Lend an initialized fragment pipeline with live program data after
/// compilation. The worker reading the prediction must already have joined.
pub unsafe fn inputs_equal(out: *const c_void, inputs: &Inputs) -> bool {
    // SAFETY: The compiled fragment remains immutable through comparison.
    unsafe {
        inputs.valid
            && slots(
                (*out.cast::<RenderPipeline>()).fs.prog_data,
                Stage::Fragment,
            )
            .is_some_and(|actual| actual.as_slice() == inputs.as_slice())
    }
}

/// The early search only has predicted slots. The final search compares
/// the two live fragment programs after all compilation workers join.
#[derive(Clone, Copy)]
pub enum LenderInputs<'a> {
    Predicted(&'a Inputs),
    Compiled(*const c_void),
}

/// # Safety
/// Lend an immutable initialized candidate and, for the final check, a
/// completed requester. Keep both pipelines and their program data live.
pub unsafe fn compatible(candidate: *const c_void, inputs: LenderInputs<'_>) -> bool {
    // SAFETY: The compiler only inspects published, successful candidates
    // under the pipeline lock. An early prediction never reads the output
    // currently being initialized by fragment compilation.
    unsafe {
        let candidate = &*candidate.cast::<RenderPipeline>();
        if candidate.vs.prog_data.is_null() || candidate.vs_borrowed {
            return false;
        }
        let Some(left) = slots(candidate.fs.prog_data, Stage::Fragment) else {
            return false;
        };
        match inputs {
            LenderInputs::Predicted(right) => right.valid && left.as_slice() == right.as_slice(),
            LenderInputs::Compiled(requested) => {
                let data = (*requested.cast::<RenderPipeline>()).fs.prog_data;
                slots(data, Stage::Fragment)
                    .is_some_and(|right| left.as_slice() == right.as_slice())
            }
        }
    }
}

/// The Metal compiler lends a device and an exclusive output slot. The
/// comparison archive can substitute a fixture's shader capture function.
#[repr(C)]
pub struct ComputeStage {
    device: *mut Device,
    shader: Ptr,
    output: *mut ComputePipeline,
    log: Ptr,
    mask: u32,
    capture: Option<unsafe extern "C" fn(*mut Device, Ptr, u32, *mut ComputePipeline, Ptr) -> bool>,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<ComputeStage>() == 48 && align_of::<ComputeStage>() == 8);
    assert!(offset_of!(ComputeStage, device) == 0 && offset_of!(ComputeStage, shader) == 8);
    assert!(offset_of!(ComputeStage, output) == 16 && offset_of!(ComputeStage, log) == 24);
    assert!(offset_of!(ComputeStage, mask) == 32 && offset_of!(ComputeStage, capture) == 40);
};

impl ComputeStage {
    /// # Safety
    /// Transfer the private NIR root. Retain the device, optional log
    /// and exclusive pipeline output through the synchronous operation.
    /// A capture function must honor the same ownership contract.
    pub unsafe fn compile(self) -> bool {
        #[cfg(feature = "compiler-test")]
        if let Some(capture) = self.capture {
            // SAFETY: The fixture takes the shader exactly once.
            return unsafe { capture(self.device, self.shader, self.mask, self.output, self.log) };
        }
        // SAFETY: The caller transfers the root and lends disjoint storage.
        unsafe { compile_compute(self.device, self.shader, self.mask, self.output, self.log) }
    }
}

/// # Safety
/// Return the exclusive live compute pipeline after its final GPU use.
pub unsafe fn release_compute_pipeline(device: Ptr, pipeline: Ptr) {
    // SAFETY: The compiler retains its device and owns the retired program.
    unsafe { destroy_compute(device.cast(), &mut *pipeline.cast()) }
}

/// # Safety
/// Transfer a compute shader and lend a live device, optional writable
/// log and disjoint output record for the call.
// SAFETY: Sole definition matching mfv3d.h's compute compiler.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_compute_compile(
    dev: *mut Device,
    cs: Ptr,
    mask: u32,
    out: *mut ComputePipeline,
    log: Ptr,
) -> bool {
    // SAFETY: The caller transfers its shader and lends disjoint storage.
    unsafe { compile_compute(dev, cs, mask, out, log) }
}

/// # Safety
/// Transfer a compute NIR root built for this device. Lend live device,
/// log and disjoint writable output records until return.
pub(crate) unsafe fn compile_compute(
    dev: *mut Device,
    cs: Ptr,
    mask: u32,
    out: *mut ComputePipeline,
    log: Ptr,
) -> bool {
    // SAFETY: Zero represents an empty pipeline. The compiler borrows the
    // device and log independently of the transferred root and new record.
    let (compiler, cs, p) = unsafe {
        out.write_bytes(0, 1);
        (Compiler::new(dev, log), Nir::take(cs), &mut *out)
    };
    let Some(mut cs) = cs else { return false };
    cs.compute(&compiler);
    let key = Key::Compute(BaseKey {
        samplers: mask,
        ..BaseKey::default()
    });
    if !compiler.compile(Stage::Compute, cs, key, &mut p.cs) {
        // SAFETY: The pipeline owns all partially initialized resources.
        unsafe { destroy_compute(dev, p) };
        return false;
    }
    // SAFETY: A successful CS compilation owns compute data. The bridge
    // writes three local sizes. GPU scratch is private to this pipeline.
    unsafe {
        let data = p.cs.prog_data;
        p.shared_size = pectin_v3d_local_size(data, p.local_size.as_mut_ptr());
        p.spill_size_per_thread = pectin_v3d_spill(data);
        if p.spill_size_per_thread != 0 {
            let count = pectin_v3d_qpus((*dev).devinfo);
            let size = 4u32
                .wrapping_mul(count)
                .wrapping_mul(p.spill_size_per_thread);
            p.spill_bo = allocate_buffer(dev, size, c"csd_spill".as_ptr(), false);
            if p.spill_bo.is_null() {
                if !log.is_null() {
                    fprintf(
                        log,
                        c"comp: cannot allocate %u bytes of spill scratch\n".as_ptr(),
                        size,
                    );
                }
                destroy_compute(dev, p);
                return false;
            }
        }
    }
    true
}

/// # Safety
/// Supply the exclusive pipeline and its device after the last GPU use.
// SAFETY: Unique mfv3d.h compute destructor.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_compute_destroy(dev: *mut Device, out: *mut ComputePipeline) {
    // SAFETY: The caller returns the exclusive initialized pipeline.
    unsafe { destroy_compute(dev, &mut *out) }
}

/// # Safety
/// Return an exclusive live compute pipeline after GPU use.
pub(crate) unsafe fn destroy_compute(dev: *mut Device, p: &mut ComputePipeline) {
    // SAFETY: Each allocation is owned by this pipeline and cleared on release.
    unsafe {
        release_buffer(dev, take(&mut p.spill_bo));
        p.spill_size_per_thread = 0;
        destroy(dev, &mut p.cs);
    }
}

/// # Safety
/// Borrow a live device, an uploaded shader with its mapped BO and program
/// data, and a writable FILE. The command words must be naturally aligned.
// SAFETY: Unique mfv3d.h disassembler.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_shader_disasm(dev: *mut Device, shader: *const Shader, out: Ptr) {
    // SAFETY: The disassembler borrows those records for this call only.
    unsafe { super::mesa::disassemble((*dev).devinfo, &*shader, out) };
}

/// # Safety
/// Lend a live device and a null or terminated directory string.
// SAFETY: Unique mfv3d.h private-directory configuration.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_device_set_shader_cache_dir(dev: *mut Device, dir: *const c_char) -> bool {
    // SAFETY: Forward the borrowed device and optional directory.
    unsafe { set_cache_directory(dev, dir) }
}

/// # Safety
/// Lend a live device and a null or terminated directory string.
pub(crate) unsafe fn set_cache_directory(dev: *mut Device, dir: *const c_char) -> bool {
    // SAFETY: The device remains live and the directory is copied before return.
    unsafe {
        let compiler = Compiler::new(dev, null_mut());
        compiler
            .cache()
            .is_some_and(|cache| !dir.is_null() && cache.set_directory(CStr::from_ptr(dir)))
    }
}

/// # Safety
/// Lend a live device for configuring the Darwin user cache.
pub(crate) unsafe fn use_user_cache(dev: *mut Device) -> bool {
    let mut path = [0; 1024];
    let Some(dir) = cache::user_path(&mut path) else {
        return false;
    };
    // SAFETY: The caller lends the live device. set_directory copies the path.
    unsafe { Compiler::new(dev, null_mut()) }
        .cache()
        .is_some_and(|cache| cache.set_directory(dir))
}

// SAFETY: Unique process-wide switch declared in mfv3d.h.
#[cfg(feature = "compiler-test")]
#[unsafe(no_mangle)]
extern "C" fn mf_shader_cache_write_behind() {
    write_cache_behind();
}

/// Enable deferred cache writes for all devices in the current process.
pub fn write_cache_behind() {
    cache::write_behind();
}

/// Borrowed from the translating pipeline or a private fragment compile job.
#[repr(C)]
pub struct AirCache {
    device: *mut Device,
    digest: *const Digest,
}

const _: () = {
    assert!(size_of::<AirCache>() == 16 && align_of::<AirCache>() == 8);
    assert!(core::mem::offset_of!(AirCache, device) == 0);
    assert!(core::mem::offset_of!(AirCache, digest) == 8);
};

impl AirCache {
    /// # Safety
    /// Keep the device live and the initialized 32-byte digest immutable.
    unsafe fn lookup(&self) -> Option<sys::Bytes> {
        // SAFETY: Compiler borrows the live device only for this lookup.
        unsafe {
            let compiler = Compiler::new(self.device, null_mut());
            compiler.cache()?.air_read(compiler.info(), &*self.digest)
        }
    }

    /// Return an owned, malloc-aligned copy of the cached AIR bytes.
    ///
    /// # Safety
    /// Keep the device and immutable digest live throughout the read.
    pub unsafe fn read(&self) -> Option<impl core::ops::Deref<Target = [u8]> + use<>> {
        // SAFETY: The caller retains both inputs until lookup returns.
        unsafe { self.lookup() }
    }

    /// # Safety
    /// Keep the device and immutable digest live and lend `n` initialized
    /// bytes for the duration of the call. Queued writes copy their inputs.
    pub unsafe fn write(&self, data: *const u8, n: usize) {
        // SAFETY: Only form a slice for a nonempty, in-range payload.
        unsafe {
            let compiler = Compiler::new(self.device, null_mut());
            if let Some(cache) = compiler.cache()
                && (1..=9 << 20).contains(&n)
            {
                cache.air_write(
                    compiler.info(),
                    &*self.digest,
                    slice::from_raw_parts(data, n),
                );
            }
        }
    }
}

/// # Safety
/// Lend a live device, a readable 32-byte digest and a disjoint writable
/// size_t. The returned allocation transfers to the caller for free().
// SAFETY: Unique mfv3d.h AIR cache read.
#[cfg(feature = "compiler-test")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_cache_read(
    dev: *mut Device,
    key: *const Digest,
    size: *mut usize,
) -> Ptr {
    // SAFETY: Inputs are borrowed only during this call, and the returned
    // Bytes releases its malloc allocation into the caller's ownership.
    unsafe {
        let cache = AirCache {
            device: dev,
            digest: key,
        };
        let Some(bytes) = cache.lookup() else {
            return null_mut();
        };
        size.write(bytes.len());
        bytes.into_raw().cast()
    }
}

/// # Safety
/// Lend a live device, readable digest and n initialized input bytes for the
/// duration of this call. Queued writes copy their inputs.
// SAFETY: Unique mfv3d.h AIR cache write.
#[cfg(feature = "compiler-test")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_cache_write(
    dev: *mut Device,
    key: *const Digest,
    data: *const u8,
    n: usize,
) {
    let cache = AirCache {
        device: dev,
        digest: key,
    };
    // SAFETY: The caller lends the live cache key and complete byte range.
    unsafe { cache.write(data, n) }
}
