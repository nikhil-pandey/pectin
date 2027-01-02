//! Read-only observations of the compiler's actual Mesa shaders. The native
//! adapter lends fields and inline accessors from Mesa 26.3.2 nir.h.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use crate::nir_ffi;
pub(super) use crate::nir_ffi::ralloc_free;
use crate::sampling_nir::{Def, instruction, lower::Inputs};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

type Ptr = *mut c_void;

#[repr(C, align(8))]
struct Variable {
    _data: [MaybeUninit<u8>; 68],
    location: i32,
    _flags: [MaybeUninit<u8>; 104],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Scalar {
    def: Ptr,
    component: u32,
}

enum Kind {
    LoadUbo,
    StoreSsbo,
    StoreShared,
    StoreDeref,
    StoreGlobal,
    GlobalAtomic,
    StoreOutput,
}

const _: () = {
    assert!(size_of::<Variable>() == 176 && align_of::<Variable>() == 8);
    assert!(offset_of!(Variable, location) == 68);
    assert!(size_of::<Scalar>() == 16 && offset_of!(Scalar, def) == 0);
    assert!(offset_of!(Scalar, component) == 8);
};

// SAFETY: compiler_abi.c verifies the scalar and variable layouts and
// exports the addresses of the inline operations from Mesa's nir.h.
unsafe extern "C" {
    fn pectin_fixture_clone_vertex(pipeline: Ptr) -> Ptr;
    safe static pectin_fixture_narrow: u32;
    safe static pectin_sample_inline_scalar_resolved: unsafe extern "C" fn(Def<'_>, u32) -> Scalar;
    safe static pectin_sample_inline_scalar_is_alu: unsafe extern "C" fn(Scalar) -> bool;
    safe static pectin_sample_inline_scalar_alu_op: unsafe extern "C" fn(Scalar) -> u32;
    safe static pectin_sample_inline_scalar_chase_alu_src:
        unsafe extern "C" fn(Scalar, u32) -> Scalar;
    safe static pectin_sample_inline_scalar_is_intrinsic: unsafe extern "C" fn(Scalar) -> bool;
    safe static pectin_sample_inline_scalar_as_intrinsic: unsafe extern "C" fn(Scalar) -> Ptr;
    safe static pectin_sample_inline_scalar_is_const: unsafe extern "C" fn(Scalar) -> bool;
    safe static pectin_sample_inline_scalar_as_float: unsafe extern "C" fn(Scalar) -> f64;
    safe static pectin_sample_inline_intrinsic_get_var:
        unsafe extern "C" fn(Ptr, u32) -> *const Variable;
    fn nir_scalar_chase_movs(value: Scalar) -> Scalar;
    fn nir_opt_constant_folding(shader: Ptr) -> bool;
}

/// # Safety
/// Retain the shader and its complete instruction list for 'a.
unsafe fn intrinsics<'a>(shader: Ptr) -> impl Iterator<Item = (Kind, Inputs<'a>)> {
    // SAFETY: Only complete intrinsic records supply a generated opcode name.
    unsafe {
        nir_ffi::functions(shader)
            .flat_map(|implementation| nir_ffi::instructions(implementation))
            .filter(|&instr| instruction::tag(instr) == instruction::INTRINSIC)
            .filter_map(|instr| {
                let inputs = Inputs::new(instr);
                let kind = match inputs.name() {
                    b"load_ubo" => Kind::LoadUbo,
                    b"store_ssbo" => Kind::StoreSsbo,
                    b"store_shared" => Kind::StoreShared,
                    b"store_deref" => Kind::StoreDeref,
                    b"store_global_2x32" => Kind::StoreGlobal,
                    b"global_atomic_2x32" => Kind::GlobalAtomic,
                    b"store_output" => Kind::StoreOutput,
                    _ => return None,
                };
                Some((kind, inputs))
            })
    }
}

fn constant(value: Def<'_>, channel: u32) -> Option<f64> {
    assert!(channel < u32::from(value.shape().0));
    // SAFETY: The selected channel is live. Follow moves before asking
    // whether its value can be projected as a floating-point constant.
    unsafe {
        let scalar = pectin_sample_inline_scalar_resolved(value, channel);
        pectin_sample_inline_scalar_is_const(scalar)
            .then(|| pectin_sample_inline_scalar_as_float(scalar))
    }
}

/// # Safety
/// Keep the private lowered compute clone live through this read-only scan.
#[cfg(feature = "comparison")]
pub(super) unsafe fn grid_reads(shader: Ptr) -> u32 {
    let mut reads = 0;
    // SAFETY: This scan keeps its private compute clone unmodified.
    for (kind, inputs) in unsafe { intrinsics(shader) } {
        if matches!(kind, Kind::LoadUbo) {
            let index = inputs.unsigned(0).expect("constant UBO index");
            if index == 31 && inputs.unsigned(1) == Some(0) {
                reads += 1;
            }
        }
    }
    reads
}

#[cfg(native_config_test)]
pub(super) struct Rest {
    pub config: u32,
    pub values: u32,
    pub loads: u32,
    pub red: f32,
}

/// # Safety
/// Take ownership of a completed private fragment and its allocation tree.
#[cfg(native_config_test)]
pub(super) unsafe fn inspect_fragment(shader: Ptr, values: bool) -> Rest {
    let label = if values { c"values" } else { c"configuration" };
    let mut rest = Rest {
        config: 0,
        values: 0,
        loads: 0,
        red: -1.0,
    };
    // SAFETY: This shader belongs to the synchronous inspection. Store
    // derefs take the value at source 1, output stores at source 0.
    unsafe {
        nir_ffi::validate(shader, label);
        for (kind, instruction) in intrinsics(shader) {
            match kind {
                Kind::LoadUbo => {
                    rest.loads += 1;
                    if !values {
                        let index = instruction.unsigned(0).expect("constant UBO index");
                        rest.config += u32::from(index == 0);
                        rest.values += u32::from(index == 1);
                    }
                }
                Kind::StoreDeref | Kind::StoreOutput => {
                    let deref = matches!(kind, Kind::StoreDeref);
                    if !deref && values {
                        continue;
                    }
                    let red = constant(instruction.value(u32::from(deref)), 0);
                    if red.is_some() || values {
                        rest.red = red.unwrap_or(-1.0) as f32;
                    }
                }
                _ => {}
            }
        }
        ralloc_free(shader);
    }
    rest
}

/// # Safety
/// Retain the published compute shader through the complete traversal.
#[cfg(feature = "comparison")]
pub(super) unsafe fn global_writes(pipeline: NonNull<c_void>) -> (u32, u32) {
    let (mut stores, mut atomics) = (0, 0);
    // SAFETY: The template belongs to this immutable compute pipeline.
    let cursor = unsafe { intrinsics(crate::compiler_ffi::template(pipeline)) };
    for (kind, _) in cursor {
        match kind {
            Kind::StoreGlobal => stores += 1,
            Kind::GlobalAtomic => atomics += 1,
            _ => {}
        }
    }
    (stores, atomics)
}

/// # Safety
/// Keep the completed compute pipeline and its template live throughout.
pub(super) unsafe fn stores_grid(pipeline: NonNull<c_void>, want: u32) -> bool {
    let mut stored = 0;
    // SAFETY: Only SSBO stores have source 0 inspected below. Every scalar
    // comes from a valid component of that source in the retained template.
    let cursor = unsafe { intrinsics(crate::compiler_ffi::template(pipeline)) };
    for (kind, instruction) in cursor {
        if !matches!(kind, Kind::StoreSsbo) {
            continue;
        }
        // SAFETY: A u2u16 has an input at index zero. Follow the moves on
        // that input before checking both sources of the parameter load.
        unsafe {
            let source = instruction.value(0);
            for channel in 0..u32::from(source.shape().0) {
                let mut value = pectin_sample_inline_scalar_resolved(source, channel);
                if pectin_sample_inline_scalar_is_alu(value)
                    && pectin_sample_inline_scalar_alu_op(value) == pectin_fixture_narrow
                {
                    value = pectin_sample_inline_scalar_chase_alu_src(value, 0);
                }
                let value = nir_scalar_chase_movs(value);
                if !pectin_sample_inline_scalar_is_intrinsic(value) {
                    return false;
                }
                let load = Inputs::new(pectin_sample_inline_scalar_as_intrinsic(value));
                if load.name() != b"load_ubo" || load.unsigned(0) != Some(31) {
                    return false;
                }
                let offset = load.unsigned(1).expect("constant grid byte offset");
                if offset.wrapping_add(u64::from(4 * value.component)) != 4 * stored {
                    return false;
                }
                stored += 1;
            }
        }
    }
    stored == u64::from(want)
}

#[derive(Default, PartialEq)]
pub(super) struct Access {
    pub ubo: [u32; 2],
    pub ssbo_store: u32,
    pub shared_store: u32,
}

/// # Safety
/// Keep the translation alive and immutable through the last observation.
pub(super) unsafe fn count_access(shader: NonNull<c_void>) -> Access {
    let mut access = Access::default();
    // SAFETY: The translation owns all instructions through this read.
    for (kind, instruction) in unsafe { intrinsics(shader.as_ptr()) } {
        match kind {
            Kind::LoadUbo => {
                if let Some(index @ 0..=1) = instruction.unsigned(0) {
                    access.ubo[index as usize] += 1;
                }
            }
            Kind::StoreSsbo => access.ssbo_store += 1,
            Kind::StoreShared => access.shared_store += 1,
            _ => {}
        }
    }
    access
}

/// # Safety
/// The shader owns each instruction through this read. Request only x or y.
unsafe fn position_channel(shader: Ptr, channel: u32) -> f64 {
    // SAFETY: The caller retains the shader and requests a position channel.
    for (kind, instruction) in unsafe { intrinsics(shader) } {
        if matches!(kind, Kind::StoreDeref) {
            // SAFETY: The deref store at zero supplies a live variable.
            let variable = unsafe { pectin_sample_inline_intrinsic_get_var(instruction.raw(), 0) };
            // SAFETY: The variable is part of the same retained vertex shader.
            if unsafe { (*variable).location } == 0 {
                return constant(instruction.value(1), channel).unwrap_or(-1.0);
            }
        }
    }
    -1.0
}

/// # Safety
/// Supply a live, published render pipeline with a packed vertex template.
pub(super) unsafe fn amplification(pipeline: NonNull<c_void>) -> (f64, f64) {
    // SAFETY: The deserialized vertex shader is private to this call. Run
    // Mesa's folding pass before reading it, then free the clone exactly once.
    unsafe {
        let shader = pectin_fixture_clone_vertex(pipeline.as_ptr());
        nir_opt_constant_folding(shader);
        let values = (position_channel(shader, 0), position_channel(shader, 1));
        ralloc_free(shader);
        values
    }
}
