//! Staged and combined compiles for test_v3d71_cl.c at 80058580.
use super::{
    NO_PREDICTION, Nir, Pipeline, Ptr, RenderPipeline, Samples, Targets, compile, compile_layered,
    prepare_vertex,
};
use crate::abi::Device;
use crate::command_list::{Output, check};
use crate::job::format::RGBA8_UNORM;
use core::ffi::c_char;
use core::mem::MaybeUninit;
use core::ptr::null_mut;

type Builder = [MaybeUninit<u64>; 5];

// SAFETY: The command-list fixture in device_mesa.c checks the builder layout.
// Each variable, instruction and definition stays inside a single live NIR root.
unsafe extern "C" {
    fn pectin_cl_builder(b: &mut Builder, dev: *mut Device, stage: u32, name: *const c_char)
    -> Ptr;
    fn pectin_cl_append(b: &mut Builder, shader: Ptr);
    fn pectin_cl_variable(
        shader: Ptr,
        name: *const c_char,
        input: bool,
        width: u32,
        slot: u32,
        interpolation: u32,
    ) -> Ptr;
    fn pectin_cl_sample(b: &mut Builder, uv: Ptr) -> Ptr;
    fn nir_tex_instr_create(shader: Ptr, sources: u32) -> Ptr;
    fn pectin_cl_source(tex: Ptr, fetch: bool, lod: bool, value: Ptr) -> bool;
    fn pectin_cl_lod(tex: Ptr, shape: &mut [u32; 2]) -> Ptr;
    fn pectin_cl_constant(source: Ptr, value: &mut u32) -> bool;
    safe static pectin_cl_vertex: u32;
    safe static pectin_cl_fragment: u32;
    safe static pectin_cl_compute: u32;
    safe static pectin_cl_pos: u32;
    safe static pectin_cl_uv: u32;
    safe static pectin_cl_position: u32;
    safe static pectin_cl_varying: u32;
    safe static pectin_cl_layer: u32;
    safe static pectin_cl_size: u32;
    safe static pectin_cl_color: u32;
    safe static pectin_cl_default: u32;
    safe static pectin_cl_smooth: u32;
    safe static pectin_cl_flat: u32;
    safe static pectin_cl_load_var: unsafe extern "C" fn(&mut Builder, Ptr) -> Ptr;
    safe static pectin_cl_store_var: unsafe extern "C" fn(&mut Builder, Ptr, Ptr, u32);
    safe static pectin_cl_load_instance_id: unsafe extern "C" fn(&mut Builder) -> Ptr;
    safe static pectin_cl_load_local_invocation_index: unsafe extern "C" fn(&mut Builder) -> Ptr;
    safe static pectin_cl_imm_float: unsafe extern "C" fn(&mut Builder, f32) -> Ptr;
    safe static pectin_cl_imm_int: unsafe extern "C" fn(&mut Builder, i32) -> Ptr;
    safe static pectin_cl_imm_ivec2: unsafe extern "C" fn(&mut Builder, i32, i32) -> Ptr;
    safe static pectin_cl_channel: unsafe extern "C" fn(&mut Builder, Ptr, u32) -> Ptr;
    safe static pectin_cl_vec4: unsafe extern "C" fn(&mut Builder, Ptr, Ptr, Ptr, Ptr) -> Ptr;
}

// A sampler can select other levels even when its explicit input is zero.
// Keep the original texel_fetch.h check independent of the lowering pass.
/// # Safety
/// Supply an unlinked, single-source texture instruction and a definition
/// in the same live shader. The borrowed LOD is valid until the next edit.
unsafe fn base_level(tex: Ptr, fetch: bool, lod: bool, value: Ptr) -> bool {
    let mut shape = [0; 2];
    let mut level = 0;
    // SAFETY: Each access follows the actual Mesa source kind and shape.
    // Read a constant only after confirming it is a scalar 32-bit LOD.
    unsafe {
        if !pectin_cl_source(tex, fetch, lod, value) {
            return false;
        }
        let source = pectin_cl_lod(tex, &mut shape);
        !source.is_null()
            && shape == [1, 32]
            && pectin_cl_constant(source, &mut level)
            && level == 0
    }
}

/// # Safety
/// Keep the offline device and Mesa types initialized until return.
pub(crate) unsafe fn texel_fetch(dev: *mut Device) {
    let b = &mut [MaybeUninit::uninit(); 5];
    // SAFETY: The one-source instruction is never inserted. Its coordinates
    // and levels come from this same root, freed only after the last query.
    unsafe {
        let root = pectin_cl_builder(b, dev, pectin_cl_compute, c"fetch_levels".as_ptr());
        let _shader = Nir::take(root).unwrap();
        let tex = nir_tex_instr_create(root, 1);
        let coords = pectin_cl_imm_ivec2(b, 0, 0);
        check!(!base_level(tex, true, false, coords), "missing level");
        let zero = pectin_cl_imm_int(b, 0);
        check!(base_level(tex, true, true, zero), "constant base");
        check!(!base_level(tex, false, true, zero), "sampled texture");
        let two = pectin_cl_imm_int(b, 2);
        check!(!base_level(tex, true, true, two), "constant higher level");
        let dynamic = pectin_cl_load_local_invocation_index(b);
        check!(!base_level(tex, true, true, dynamic), "dynamic level");
    }
}

/// # Safety
/// Supply a live device and consume the returned vertex root once.
unsafe fn vertex(dev: *mut Device, layered: bool, points: bool) -> Ptr {
    let b = &mut [MaybeUninit::uninit(); 5];
    let mode = pectin_cl_default;
    // SAFETY: Slot names and interpolation modes come from Mesa. Each store
    // writes exactly the components declared on its destination variable.
    unsafe {
        let vs = pectin_cl_builder(b, dev, pectin_cl_vertex, c"quad_vs".as_ptr());
        let pos = pectin_cl_variable(vs, c"pos".as_ptr(), true, 2, pectin_cl_pos, mode);
        let uv = pectin_cl_variable(vs, c"uv".as_ptr(), true, 2, pectin_cl_uv, mode);
        let position =
            pectin_cl_variable(vs, c"position".as_ptr(), false, 4, pectin_cl_position, mode);
        let varying = pectin_cl_variable(vs, c"v_uv".as_ptr(), false, 2, pectin_cl_varying, mode);
        let input = pectin_cl_load_var(b, pos);
        let x = pectin_cl_channel(b, input, 0);
        let y = pectin_cl_channel(b, input, 1);
        let z = pectin_cl_imm_float(b, 0.0);
        let w = pectin_cl_imm_float(b, 1.0);
        let value = pectin_cl_vec4(b, x, y, z, w);
        pectin_cl_store_var(b, position, value, 15);
        let value = pectin_cl_load_var(b, uv);
        pectin_cl_store_var(b, varying, value, 3);
        if layered {
            pectin_cl_append(b, vs);
            let layer = pectin_cl_variable(
                vs,
                c"layer".as_ptr(),
                false,
                0,
                pectin_cl_layer,
                pectin_cl_flat,
            );
            let instance = pectin_cl_load_instance_id(b);
            pectin_cl_store_var(b, layer, instance, 1);
        }
        if points {
            pectin_cl_append(b, vs);
            let size =
                pectin_cl_variable(vs, c"point_size".as_ptr(), false, 1, pectin_cl_size, mode);
            let seven = pectin_cl_imm_float(b, 7.0);
            pectin_cl_store_var(b, size, seven, 1);
        }
        vs
    }
}

/// # Safety
/// Supply a live device and consume the returned fragment root once.
unsafe fn fragment(dev: *mut Device) -> Ptr {
    let b = &mut [MaybeUninit::uninit(); 5];
    // SAFETY: The sampler takes the interpolated float2 and writes a float4.
    unsafe {
        let fs = pectin_cl_builder(b, dev, pectin_cl_fragment, c"quad_fs".as_ptr());
        let uv = pectin_cl_variable(
            fs,
            c"v_uv".as_ptr(),
            true,
            2,
            pectin_cl_varying,
            pectin_cl_smooth,
        );
        let out = pectin_cl_variable(
            fs,
            c"color".as_ptr(),
            false,
            4,
            pectin_cl_color,
            pectin_cl_default,
        );
        let coord = pectin_cl_load_var(b, uv);
        let color = pectin_cl_sample(b, coord);
        pectin_cl_store_var(b, out, color, 15);
        fs
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Case {
    Quad,
    Resolve,
    Layers,
    Points,
    LayeredPoints,
}

/// # Safety
/// Keep the device initialized until the returned pipeline is destroyed.
pub(crate) unsafe fn build(
    dev: *mut Device,
    case: Case,
    log: Option<&Output>,
) -> Option<RenderPipeline> {
    use Case::*;
    let mut out = RenderPipeline::default();
    let attributes = [2u8, 2];
    let points = matches!(case, Points | LayeredPoints);
    let layered = matches!(case, Layers | LayeredPoints);
    let log = log.map_or(null_mut(), Output::raw);
    // SAFETY: The compiler consumes each fresh shader once. Partial layered
    // failure releases the as-yet unconsumed VS. Only successfully initialized
    // fragment stages are passed to the second compilation step.
    unsafe {
        if matches!(case, Quad | Points) {
            let vs = vertex(dev, false, points);
            let fs = fragment(dev);
            return compile(
                dev,
                vs,
                fs,
                2,
                attributes.as_ptr(),
                Targets::default(),
                null_mut(),
                NO_PREDICTION,
                &mut out,
                log,
            )
            .then_some(out);
        }
        let mut vs = null_mut();
        if layered {
            vs = vertex(dev, true, points);
            prepare_vertex(dev, vs);
        }
        let samples = Samples {
            msaa: matches!(case, Resolve),
            ..Samples::default()
        };
        let targets = Targets {
            formats: &[RGBA8_UNORM],
            ..Targets::default()
        };
        if !compile(
            dev,
            null_mut(),
            fragment(dev),
            2,
            attributes.as_ptr(),
            targets,
            &samples,
            NO_PREDICTION,
            &mut out,
            log,
        ) {
            drop(Nir::take(vs));
            return None;
        }
        let ok = if layered {
            compile_layered(
                dev,
                vs,
                if points { 0 } else { 2 },
                &mut out,
                crate::device_ffi::STDERR,
            )
        } else {
            let vs = Nir::take(vertex(dev, false, false)).unwrap();
            Pipeline::open(dev, log, &mut out).vertices(vs, 0)
        };
        ok.then_some(out)
    }
}

/// # Safety
/// The pipeline's three uploaded shaders and the device must be live.
pub(crate) unsafe fn report(dev: *mut Device, pipe: &RenderPipeline, file: &Output) {
    for (label, shader) in [
        (c"\n== coordinate shader ==\n", &pipe.cs),
        (c"\n== vertex shader ==\n", &pipe.vs),
        (c"\n== fragment shader ==\n", &pipe.fs),
    ] {
        file.label(label);
        // SAFETY: Each successful stage owns its complete instruction range.
        unsafe { super::super::mesa::disassemble((*dev).devinfo.cast(), shader, file.raw()) };
    }
}
