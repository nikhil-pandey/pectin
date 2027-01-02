//! Read-only observations of the compiler's actual Mesa shaders. The native
//! adapter lends fields and inline accessors from Mesa 26.3.2 nir.h.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr::{self, NonNull};

type Ptr = *mut c_void;
type Intrinsic = *const c_void;

#[repr(C)]
struct Cursor {
    shader: Ptr,
    function: Ptr,
    block: Ptr,
    instruction: Ptr,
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
    assert!(size_of::<Cursor>() == 32 && offset_of!(Cursor, shader) == 0);
    assert!(offset_of!(Cursor, function) == 8 && offset_of!(Cursor, block) == 16);
    assert!(offset_of!(Cursor, instruction) == 24);
    assert!(size_of::<Scalar>() == 16 && offset_of!(Scalar, def) == 0);
    assert!(offset_of!(Scalar, component) == 8);
};

// SAFETY: compiler_abi.c verifies the two shared records. Each query borrows
// an instruction in the retained shader. Mesa's nir.h and util/ralloc.h
// declare the three non-inline operations used directly below.
unsafe extern "C" {
    fn pectin_fixture_compute_template(pipeline: Ptr) -> Ptr;
    fn pectin_fixture_clone_vertex(pipeline: Ptr) -> Ptr;
    fn pectin_fixture_next(cursor: &mut Cursor, out: &mut Intrinsic) -> u8;
    fn pectin_fixture_ubo_index(instruction: Intrinsic, index: &mut u64) -> bool;
    fn pectin_fixture_components(instruction: Intrinsic) -> u32;
    fn pectin_fixture_resolve(instruction: Intrinsic, source: u32, channel: u32) -> Scalar;
    fn pectin_fixture_u2u16(value: Scalar) -> bool;
    fn pectin_fixture_alu_input(value: Scalar) -> Scalar;
    fn pectin_fixture_load(value: Scalar, index: &mut u64, offset: &mut u64) -> bool;
    fn pectin_fixture_position(instruction: Intrinsic) -> bool;
    fn pectin_fixture_constant(value: Scalar, result: &mut f64) -> bool;
    fn nir_scalar_chase_movs(value: Scalar) -> Scalar;
    fn nir_opt_constant_folding(shader: Ptr) -> bool;
    pub(super) fn ralloc_free(shader: Ptr);
}

impl Cursor {
    /// # Safety
    /// Retain a live, immutable shader until the last instruction is read.
    unsafe fn new(shader: Ptr) -> Self {
        Self {
            shader,
            function: ptr::null_mut(),
            block: ptr::null_mut(),
            instruction: ptr::null_mut(),
        }
    }
}

impl Iterator for Cursor {
    type Item = (Kind, Intrinsic);

    fn next(&mut self) -> Option<Self::Item> {
        let mut instruction = ptr::null();
        // SAFETY: The shader is retained through the traversal. Mesa
        // advances only this cursor and writes the current intrinsic.
        let kind = match unsafe { pectin_fixture_next(self, &mut instruction) } {
            0 => return None,
            1 => Kind::LoadUbo,
            2 => Kind::StoreSsbo,
            3 => Kind::StoreShared,
            4 => Kind::StoreDeref,
            5 => Kind::StoreGlobal,
            6 => Kind::GlobalAtomic,
            7 => Kind::StoreOutput,
            _ => unreachable!("unknown intrinsic tag"),
        };
        Some((kind, instruction))
    }
}

/// # Safety
/// Keep the private lowered compute clone live through this read-only scan.
#[cfg(feature = "comparison")]
pub(super) unsafe fn grid_reads(shader: Ptr) -> u32 {
    // SAFETY: The adapter checks the offset source for a constant before reading it.
    unsafe extern "C" {
        fn pectin_group_offset(instruction: Intrinsic, offset: &mut u64) -> bool;
    }
    let mut reads = 0;
    // SAFETY: The clone remains live and unchanged. Only load_ubo has
    // its parameter index and byte offset inspected.
    for (kind, instruction) in unsafe { Cursor::new(shader) } {
        if matches!(kind, Kind::LoadUbo) {
            let (mut index, mut offset) = (0, 0);
            // SAFETY: A load_ubo has both sources in this order.
            unsafe {
                assert!(pectin_fixture_ubo_index(instruction, &mut index));
                if index == 31 && pectin_group_offset(instruction, &mut offset) && offset == 0 {
                    reads += 1;
                }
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
    // SAFETY: The adapter invokes Mesa validation in the same debug mode
    // as the compiler and reads the constant load_ubo source directly.
    unsafe extern "C" {
        fn pectin_fixture_validate(shader: Ptr, label: *const core::ffi::c_char);
        fn pectin_fixture_buffer_index(load: Intrinsic) -> u64;
    }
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
        pectin_fixture_validate(shader, label.as_ptr());
        for (kind, instruction) in Cursor::new(shader) {
            match kind {
                Kind::LoadUbo => {
                    rest.loads += 1;
                    if !values {
                        let index = pectin_fixture_buffer_index(instruction);
                        rest.config += u32::from(index == 0);
                        rest.values += u32::from(index == 1);
                    }
                }
                Kind::StoreDeref | Kind::StoreOutput => {
                    let deref = matches!(kind, Kind::StoreDeref);
                    if !deref && values {
                        continue;
                    }
                    let scalar = pectin_fixture_resolve(instruction, u32::from(deref), 0);
                    let mut red = -1.0;
                    if pectin_fixture_constant(scalar, &mut red) || values {
                        rest.red = red as f32;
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
    let cursor = unsafe { Cursor::new(pectin_fixture_compute_template(pipeline.as_ptr())) };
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
    let cursor = unsafe { Cursor::new(pectin_fixture_compute_template(pipeline.as_ptr())) };
    for (kind, instruction) in cursor {
        if !matches!(kind, Kind::StoreSsbo) {
            continue;
        }
        // SAFETY: A u2u16 has an input at index zero. Follow the moves on
        // that input before checking both sources of the parameter load.
        unsafe {
            for channel in 0..pectin_fixture_components(instruction) {
                let mut value = pectin_fixture_resolve(instruction, 0, channel);
                if pectin_fixture_u2u16(value) {
                    value = pectin_fixture_alu_input(value);
                }
                let value = nir_scalar_chase_movs(value);
                let (mut index, mut offset) = (0, 0);
                if !pectin_fixture_load(value, &mut index, &mut offset)
                    || index != 31
                    || offset.wrapping_add(u64::from(4 * value.component)) != 4 * stored
                {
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
    for (kind, instruction) in unsafe { Cursor::new(shader.as_ptr()) } {
        match kind {
            Kind::LoadUbo => {
                let mut index = 0;
                // SAFETY: The accessor checks that the UBO index is constant.
                if unsafe { pectin_fixture_ubo_index(instruction, &mut index) } && index < 2 {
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
    for (kind, instruction) in unsafe { Cursor::new(shader) } {
        // SAFETY: Only a deref store has its variable queried. Its position
        // value at source 1 has both channels requested by this workload.
        if matches!(kind, Kind::StoreDeref) && unsafe { pectin_fixture_position(instruction) } {
            let mut value = -1.0;
            // SAFETY: Read the scalar as a float only if it is constant.
            unsafe {
                let scalar = pectin_fixture_resolve(instruction, 1, channel);
                pectin_fixture_constant(scalar, &mut value);
            }
            return value;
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
