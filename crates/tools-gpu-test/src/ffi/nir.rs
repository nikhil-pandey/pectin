//! Only the Mesa builder callbacks manipulate raw SSA definitions. Each
//! callback finishes before gpu_nir_abi.c returns the owning shader.

use super::device::Handle;
use core::ffi::{CStr, c_char};
use core::ptr::null;

type Value = Handle;
type Fragment = unsafe extern "C" fn(Handle, Value) -> Value;
type Compute = unsafe extern "C" fn(Handle);

pub(crate) const GROUP_SIZE: u32 = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shader {
    Quad,
    Flat,
    Uv,
    Texc,
    Color,
    Depth,
    SampleDepth,
}

#[derive(Clone, Copy)]
pub(crate) enum Kernel {
    VecAdd,
    Shared,
}

// SAFETY: gpu_nir_abi.c supplies inline NIR builders for the pinned Mesa.
// All builders, variables and SSA definitions stay inside one synchronous
// call and its ralloc tree. The pipeline compiler consumes the result.
unsafe extern "C" {
    fn pectin_gpu_vertex(
        device: Handle,
        name: *const c_char,
        input: *const c_char,
        output: *const c_char,
        pos: u32,
        width: u32,
    ) -> Handle;
    fn pectin_gpu_fragment(
        device: Handle,
        name: *const c_char,
        varying: *const c_char,
        width: u32,
        emit: Option<Fragment>,
    ) -> Handle;
    fn pectin_gpu_compute(device: Handle, name: *const c_char, width: u32, emit: Compute)
    -> Handle;
    fn pectin_gpu_sample(b: Handle, uv: Value) -> Value;
    fn pectin_gpu_vec2(b: Handle, x: f32, y: f32) -> Value;
    fn pectin_gpu_float(b: Handle, x: f32) -> Value;
    fn pectin_gpu_channel(b: Handle, v: Value, i: u32) -> Value;
    fn pectin_gpu_rgba(b: Handle, r: Value, g: Value, blue: Value, a: Value) -> Value;
    fn pectin_gpu_color(b: Handle, r: f32, g: f32, blue: f32, a: f32) -> Value;
    fn pectin_gpu_gid(b: Handle) -> Value;
    fn pectin_gpu_lid(b: Handle) -> Value;
    fn pectin_gpu_byte_offset(b: Handle, index: Value) -> Value;
    fn pectin_gpu_load(b: Handle, slot: u32, offset: Value) -> Value;
    fn pectin_gpu_uniform(b: Handle, slot: u32) -> Value;
    fn pectin_gpu_store(b: Handle, slot: u32, offset: Value, v: Value);
    fn pectin_gpu_shared(b: Handle, size: u32) -> Handle;
    fn pectin_gpu_base(b: Handle, var: Handle) -> Handle;
    fn pectin_gpu_fmul(b: Handle, x: Value, y: Value) -> Value;
    fn pectin_gpu_fadd(b: Handle, x: Value, y: Value) -> Value;
    fn pectin_gpu_iadd(b: Handle, x: Value, y: Value) -> Value;
    fn pectin_gpu_increment(b: Handle, x: Value) -> Value;
    fn pectin_gpu_mask(b: Handle, x: Value, mask: u32) -> Value;
    fn pectin_gpu_subtract(b: Handle, x: u32, y: Value) -> Value;
    fn pectin_gpu_store_shared(b: Handle, base: Handle, i: Value, v: Value);
    fn pectin_gpu_load_shared(b: Handle, base: Handle, i: Value) -> Value;
    fn pectin_gpu_barrier(b: Handle);
}

/// # Safety
/// Supply a live builder. This shader has no inputs.
unsafe extern "C" fn flat(b: Handle, _: Value) -> Value {
    // SAFETY: The live builder allocates this constant in its shader.
    unsafe { pectin_gpu_color(b, 1.0, 0.0, 1.0, 1.0) }
}

/// # Safety
/// Supply a live builder and its two-component varying.
unsafe extern "C" fn uv(b: Handle, v: Value) -> Value {
    // SAFETY: Both channels are in bounds and all four components are scalar f32.
    unsafe {
        pectin_gpu_rgba(
            b,
            pectin_gpu_channel(b, v, 0),
            pectin_gpu_channel(b, v, 1),
            pectin_gpu_float(b, 0.0),
            pectin_gpu_float(b, 1.0),
        )
    }
}

/// # Safety
/// Supply a live builder. This shader has no inputs.
unsafe extern "C" fn texc(b: Handle, _: Value) -> Value {
    // SAFETY: Sample with the two coordinates from this same builder.
    unsafe { pectin_gpu_sample(b, pectin_gpu_vec2(b, 0.5, 0.5)) }
}

extern "C" fn color(_: Handle, v: Value) -> Value {
    v
}

/// # Safety
/// Supply a live builder and its two-component varying.
unsafe extern "C" fn depth(b: Handle, v: Value) -> Value {
    // SAFETY: A 2D texture sample has four components. Broadcast the first.
    unsafe {
        let d = pectin_gpu_channel(b, pectin_gpu_sample(b, v), 0);
        pectin_gpu_rgba(b, d, d, d, pectin_gpu_float(b, 1.0))
    }
}

/// # Safety
/// Supply the live device for the whole call and consume both returned shaders.
pub(super) unsafe fn render(device: Handle, shader: Shader) -> (Handle, Handle, [u8; 2]) {
    let (name, attr, varying, components) = match shader {
        Shader::Color | Shader::Depth => (c"vs_3d", c"col", c"v_col", [3u8, 4]),
        _ => (c"quad_vs", c"uv", c"v_uv", [2u8, 2]),
    };
    let (fs, width, emit): (&CStr, u32, Option<Fragment>) = match shader {
        Shader::Quad => (c"quad_fs", 2, Some(pectin_gpu_sample)),
        Shader::Flat => (c"flat_fs", 0, Some(flat)),
        Shader::Uv => (c"uv_fs", 2, Some(uv)),
        Shader::Texc => (c"texc_fs", 0, Some(texc)),
        Shader::Color => (c"fs_3d", 4, Some(color)),
        Shader::Depth => (c"fs_depth_only", 0, None),
        Shader::SampleDepth => (c"fs_sample_depth", 2, Some(depth)),
    };
    // SAFETY: The static names and matched vector widths satisfy each callback.
    // A depth-only shader intentionally has no color output or callback.
    unsafe {
        let vs = pectin_gpu_vertex(
            device,
            name.as_ptr(),
            attr.as_ptr(),
            varying.as_ptr(),
            components[0].into(),
            components[1].into(),
        );
        let input = if width == 0 { null() } else { varying.as_ptr() };
        let fs = pectin_gpu_fragment(device, fs.as_ptr(), input, width, emit);
        (vs, fs, components)
    }
}

/// # Safety
/// Supply a live compute builder for the duration of this callback.
unsafe extern "C" fn vec_add(b: Handle) {
    // SAFETY: These 32-bit scalar operations use a single builder. Each buffer
    // element is four bytes and the dispatch binds all three SSBOs and UBO 1.
    unsafe {
        let offset = pectin_gpu_byte_offset(b, pectin_gpu_gid(b));
        let a = pectin_gpu_load(b, 0, offset);
        let rhs = pectin_gpu_load(b, 1, offset);
        let k = pectin_gpu_uniform(b, 1);
        let result = pectin_gpu_fadd(b, pectin_gpu_fmul(b, a, k), rhs);
        pectin_gpu_store(b, 2, offset, result);
    }
}

/// # Safety
/// Supply a live compute builder with GROUP_SIZE invocations per workgroup.
unsafe extern "C" fn shared(b: Handle) {
    // SAFETY: Local IDs and both derived indices address the 64-word shared
    // tile. All values belong to this builder. The workgroup synchronizes
    // shared writes before either read and writes one result per global ID.
    unsafe {
        let tile = pectin_gpu_shared(b, GROUP_SIZE);
        let gid = pectin_gpu_gid(b);
        let lid = pectin_gpu_lid(b);
        let val = pectin_gpu_load(b, 0, pectin_gpu_byte_offset(b, gid));
        let base = pectin_gpu_base(b, tile);
        let rev = pectin_gpu_subtract(b, GROUP_SIZE - 1, lid);
        pectin_gpu_store_shared(b, base, rev, val);
        pectin_gpu_barrier(b);
        let first = pectin_gpu_load_shared(b, base, lid);
        let next = pectin_gpu_mask(b, pectin_gpu_increment(b, lid), GROUP_SIZE - 1);
        let second = pectin_gpu_load_shared(b, base, next);
        let value = pectin_gpu_iadd(b, first, second);
        pectin_gpu_store(b, 1, pectin_gpu_byte_offset(b, gid), value);
    }
}

/// # Safety
/// Supply a live device and consume the returned shader.
pub(super) unsafe fn compute(device: Handle, kernel: Kernel) -> Handle {
    let (name, emit): (&CStr, Compute) = match kernel {
        Kernel::VecAdd => (c"cs_vecadd", vec_add),
        Kernel::Shared => (c"cs_shared", shared),
    };
    // SAFETY: The native builder lends exactly one live shader to the callback.
    unsafe { pectin_gpu_compute(device, name.as_ptr(), GROUP_SIZE, emit) }
}
