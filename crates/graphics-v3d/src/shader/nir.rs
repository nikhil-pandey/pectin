//! NIR pass ordering and conversion traversal. Rust owns editable walks.
//! The native adapter checks the layouts and exposes Mesa's inline functions.
#![allow(unsafe_code, reason = "Mesa NIR ownership and iterators")]

use super::builder::Builder;
use super::mesa::{Compiler, digest, ralloc_free};
use super::serialization;
use super::sys::{Array, Bytes};
use super::{FragmentKey, Inputs, Samples, Stage, Targets};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::{NonNull, null_mut};
use intrinsics::Pass;

// Adapted from Mesa 26.3.2 src/compiler/nir/nir.h, Copyright © 2014 Connor Abbott,
// and src/compiler/shader_info.h, Copyright © 2016 Intel Corporation.
// SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
/// Live prefix of Mesa's shader record. Project only the fields appropriate
/// to the current stage. Keep graph borrows out of calls that edit the shader.
#[repr(C)]
pub struct ShaderPrefix {
    _variables: [MaybeUninit<u64>; 5],
    options: *const c_void,
    _labels: [MaybeUninit<u64>; 2],
    internal: bool,
    _source: [MaybeUninit<u8>; 47],
    pub stage: i8,
    _adjacent_stages: [MaybeUninit<u8>; 3],
    pub textures: u8,
    _resource_counts: [MaybeUninit<u8>; 3],
    pub images: u8,
    _binding_masks: [MaybeUninit<u8>; 23],
    pub outputs_written: u64,
    _usage: [MaybeUninit<u8>; 212],
    pub shared: u32,
    _flags: [MaybeUninit<u8>; 8],
    pub workgroup: [u16; 3],
    _subgroups: [MaybeUninit<u8>; 18],
    pub inline_and_clip: u8,
    _flags_and_sizes: [MaybeUninit<u8>; 3],
    io: u8,
    pub memory: u8,
    pub workgroup_flags: u8,
    _remaining_flags: [MaybeUninit<u8>; 9],
    pub fragment_flags: u8,
}

impl ShaderPrefix {
    const SEPARATE: u8 = 1 << 1;
    pub const EXPLICIT_LAYOUT: u8 = 1;
    pub const VARIABLE_SIZE: u8 = 1 << 2;
}

const _: () = {
    assert!(size_of::<ShaderPrefix>() == 424 && align_of::<ShaderPrefix>() == 8);
    assert!(offset_of!(ShaderPrefix, options) == 40 && offset_of!(ShaderPrefix, internal) == 64);
    assert!(offset_of!(ShaderPrefix, stage) == 112);
    assert!(offset_of!(ShaderPrefix, textures) == 116 && offset_of!(ShaderPrefix, images) == 120);
    assert!(offset_of!(ShaderPrefix, outputs_written) == 144);
    assert!(offset_of!(ShaderPrefix, shared) == 364 && offset_of!(ShaderPrefix, workgroup) == 376);
    assert!(offset_of!(ShaderPrefix, inline_and_clip) == 400);
    assert!(offset_of!(ShaderPrefix, io) == 404 && offset_of!(ShaderPrefix, memory) == 405);
    assert!(offset_of!(ShaderPrefix, workgroup_flags) == 406);
    assert!(offset_of!(ShaderPrefix, fragment_flags) == 416);
};

/// # Safety
/// Retain a live Mesa shader while reading its static compiler options.
pub unsafe fn shader_options(shader: *const c_void) -> *const c_void {
    // SAFETY: Only the checked options slot of the live shader is read.
    unsafe { (*shader.cast::<ShaderPrefix>()).options }
}

#[derive(Clone, Copy)]
struct Input {
    location: i32,
    driver: u32,
    fraction: u32,
    length: u32,
    elements: u32,
    compact: bool,
}

type Raw = *mut c_void;

// Mesa 26.3.2 compiler/nir/nir.h. Read only the initialized channel
// count and width. The definition starts with a circular list of uses.
#[repr(C, align(8))]
struct Definition {
    uses: Link,
    _index: MaybeUninit<u32>,
    components: u8,
    bits: u8,
}

// Mesa 26.3.2 src/util/list.h. Copyright 2006 VMware, Inc., Bismarck, ND. USA.
// All Rights Reserved. SPDX-License-Identifier: MIT. See third_party/licenses/mesa-runtime.txt.
#[repr(C)]
struct Link {
    _previous: MaybeUninit<*const Link>,
    next: *const Link,
}

#[repr(C)]
struct Operand {
    _parent: MaybeUninit<usize>,
    link: Link,
    def: *mut Definition,
}

// Mesa 26.3.2 src/compiler/nir/nir_builder_opcodes_h.py, © 2015 Broadcom.
// SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
#[repr(C)]
#[derive(Clone, Copy)]
struct Stream {
    _unused: i32,
    id: u32,
}

#[repr(C)]
struct Ops {
    deref: unsafe extern "C" fn(&mut Builder, Raw) -> Raw,
    element: unsafe extern "C" fn(&mut Builder, Raw, i64) -> Raw,
    load: unsafe extern "C" fn(&mut Builder, Raw) -> Raw,
    integer: unsafe extern "C" fn(&mut Builder, i32) -> Raw,
    u32: unsafe extern "C" fn(&mut Builder, Raw) -> Raw,
    primitive_id: unsafe extern "C" fn(&mut Builder) -> Raw,
    and_imm: unsafe extern "C" fn(&mut Builder, Raw, u64) -> Raw,
    to_bool: unsafe extern "C" fn(&mut Builder, Raw) -> Raw,
    select: unsafe extern "C" fn(&mut Builder, Raw, Raw, Raw) -> Raw,
    copy: unsafe extern "C" fn(&mut Builder, Raw, Raw),
    store: unsafe extern "C" fn(&mut Builder, Raw, Raw, u32),
    emit: unsafe extern "C" fn(&mut Builder, Stream) -> Raw,
    end: unsafe extern "C" fn(&mut Builder, Stream) -> Raw,
    float_imm: unsafe extern "C" fn(&mut Builder, f64, u32) -> Raw,
    channel: unsafe extern "C" fn(&mut Builder, Raw, u32) -> Raw,
    vector: unsafe extern "C" fn(&mut Builder, *mut Raw, u32) -> Raw,
    umin_imm: unsafe extern "C" fn(&mut Builder, Raw, u64) -> Raw,
    add: unsafe extern "C" fn(&mut Builder, Raw, Raw) -> Raw,
    group_base: unsafe extern "C" fn(&mut Builder, u32) -> Raw,
    replace: unsafe extern "C" fn(Raw, Raw),
    rewrite: unsafe extern "C" fn(Raw, Raw),
    rewrite_after: unsafe extern "C" fn(Raw, Raw),
    store_output: u32,
    raster_samples: u32,
    workgroup_id: u32,
}

const _: () = {
    assert!(size_of::<Link>() == 16 && align_of::<Link>() == 8 && offset_of!(Link, next) == 8);
    assert!(size_of::<Operand>() == 32 && align_of::<Operand>() == 8);
    assert!(offset_of!(Operand, link) == 8 && offset_of!(Operand, def) == 24);
    assert!(offset_of!(Definition, uses) == 0);
    assert!(size_of::<Definition>() == 24 && align_of::<Definition>() == 8);
    assert!(offset_of!(Definition, components) == 20 && offset_of!(Definition, bits) == 21);
    assert!(size_of::<Stream>() == 8 && align_of::<Stream>() == 4 && offset_of!(Stream, id) == 4);
    assert!(size_of::<Ops>() == 192 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, primitive_id) == 40 && offset_of!(Ops, copy) == 72);
    assert!(offset_of!(Ops, end) == 96 && offset_of!(Ops, float_imm) == 104);
    assert!(offset_of!(Ops, group_base) == 144 && offset_of!(Ops, rewrite_after) == 168);
    assert!(offset_of!(Ops, store_output) == 176 && offset_of!(Ops, workgroup_id) == 184);
};

// SAFETY: mfv3d_shader_abi.c checks the LP64 records and publishes
// one immutable set of function pointers and intrinsic IDs.
unsafe extern "C" {
    safe static pectin_shader_ops: Ops;
}

// SAFETY: These declarations correspond to Mesa's nir.h, v3d_compiler.h
// and the generated-builder accessors in mfv3d_shader_abi.c. Unless noted,
// a pass borrows one valid exclusive shader and retains no caller storage.
unsafe extern "C" {
    fn nir_shader_clone(parent: *mut c_void, nir: *mut c_void) -> *mut c_void;
    fn v3d_optimize_nir(compiler: *mut c_void, nir: *mut c_void);
    fn pectin_nir_debug(dump: bool) -> u32;
    fn nir_shader_replace(destination: *mut c_void, source: *mut c_void);
    fn nir_assign_io_var_locations(shader: Raw, mode: u32);
    pub(super) safe static pectin_pass_nir_shader_get_entrypoint: unsafe extern "C" fn(Raw) -> Raw;
    fn nir_shader_gather_info(shader: Raw, entry: Raw);
}

// Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}. See traversal.rs
// for the corresponding validation, clone and print hooks.
// Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
// SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum NirMetadata {
    None = 0,
    ControlFlow = 0x83,
    All = !8,
}

/// Mesa's intrinsic pass always preserves control flow in these shaders.
/// Instruction passes select the metadata appropriate to their edits.
#[derive(Clone, Copy)]
pub enum NirPass {
    Intrinsics,
    Instructions(NirMetadata),
}

mod optimization;
pub use optimization::NirOptimization;
pub mod traversal;

pub(super) struct Nir(NonNull<c_void>);

impl Drop for Nir {
    fn drop(&mut self) {
        // SAFETY: This is the unique owner of a transferred or cloned NIR root.
        unsafe { ralloc_free(self.raw()) };
    }
}

impl Nir {
    /// # Safety
    /// The caller transfers an exclusive valid ralloc shader or null.
    pub unsafe fn take(raw: *mut c_void) -> Option<Self> {
        NonNull::new(raw).map(Self)
    }

    pub fn raw(&self) -> *mut c_void {
        self.0.as_ptr()
    }

    pub fn duplicate(&self) -> Option<Self> {
        // SAFETY: Mesa reads the live shader and returns a distinct root.
        unsafe { Self::take(nir_shader_clone(null_mut(), self.raw())) }
    }

    pub fn stage(&self) -> i32 {
        // SAFETY: The shader info is initialized by the original builder.
        unsafe { i32::from((*self.raw().cast::<ShaderPrefix>()).stage) }
    }

    fn outputs(&self) -> u64 {
        // SAFETY: Mesa initializes this shader's output mask before use.
        unsafe { (*self.raw().cast::<ShaderPrefix>()).outputs_written }
    }

    pub fn point_size(&self) -> bool {
        self.outputs() & (1 << 12) != 0
    }

    pub fn debug(&mut self, dump: bool) -> u32 {
        // SAFETY: Only the private shader's flag changes before Mesa reads
        // the device debug configuration and reports its current mask.
        unsafe {
            if dump {
                (*self.raw().cast::<ShaderPrefix>()).internal = false;
            }
            pectin_nir_debug(dump)
        }
    }

    fn separate(&mut self) {
        // SAFETY: The exclusive shader owns its packed IO flags.
        unsafe { (*self.raw().cast::<ShaderPrefix>()).io |= ShaderPrefix::SEPARATE }
    }

    fn assign_locations(&mut self) {
        // SAFETY: Both variable lists belong to this live root. Assign input
        // locations before outputs, as expected by the V3D lowering passes.
        unsafe {
            nir_assign_io_var_locations(self.raw(), 1 << 2);
            nir_assign_io_var_locations(self.raw(), 1 << 3);
        }
    }

    fn gather(&mut self) {
        // SAFETY: Resolve the entry again after each sequence of passes.
        unsafe {
            let s = self.raw();
            nir_shader_gather_info(s, pectin_pass_nir_shader_get_entrypoint(s));
        }
    }

    pub fn serialize(&self) -> Option<Bytes> {
        // SAFETY: No pass mutates this shader during the synchronous borrow.
        unsafe { serialization::serialize(self.raw()) }
    }

    pub fn stored(&mut self, compiler: &Compiler<'_>, prepare: impl FnOnce(&mut Self)) {
        let Some(cache) = compiler.cache().filter(|c| c.configured()) else {
            return prepare(self);
        };
        let Some(input) = self.serialize() else {
            return prepare(self);
        };
        let key = digest(&[b"prepared", &input]);
        drop(input);
        let bytes = if let Some(bytes) = cache.air_read(compiler.info(), &key) {
            bytes
        } else {
            prepare(self);
            let Some(bytes) = self.serialize() else {
                return;
            };
            cache.air_write(compiler.info(), &key, &bytes);
            bytes
        };
        // Re-deserialize on a miss too, so that both paths key the same program.
        // SAFETY: The input is either this shader's just-serialized NIR or its
        // checked private cache entry for this build, stage and device.
        // The existing shader supplies its static compiler options. Mesa
        // consumes the new root while retaining the original shader address.
        unsafe {
            let options = shader_options(self.raw());
            let source = serialization::deserialize(options, &bytes);
            nir_shader_replace(self.raw(), source);
        }
    }

    pub fn render(&mut self) {
        let s = self.raw();
        // SAFETY: The active render shader and its entrypoint remain owned
        // across these synchronous NIR passes. No internal references escape.
        unsafe {
            self.separate();
            NirOptimization::LowerVaryings.run(s);
            NirOptimization::LowerInitializers.run(s);
            if self.stage() == Stage::Vertex.mesa_stage() {
                // Vertex inputs and outputs share VPM space, so stores must
                // follow loads. Split whole clip-array copies for SSA.
                NirOptimization::LowerOutputTemporaries.run(s);
                NirOptimization::LowerGlobals.run(s);
                NirOptimization::SplitCopies.run(s);
            }
            NirOptimization::LowerVariables.run(s);
            NirOptimization::LowerSystemValues.run(s);
            NirOptimization::LowerIoArrays.run(s);
            if self.stage() == Stage::Fragment.mesa_stage() {
                NirOptimization::RemoveDeadOutputs.run(s);
                self.assign_locations();
                NirOptimization::LowerIo.run(s);
            } else {
                // v3d_compile lowers vertex IO itself.
                self.assign_locations();
            }
        }
        self.optimize();
    }

    fn optimize(&mut self) {
        let s = self.raw();
        // SAFETY: Each synchronous pass consumes its own traversal before
        // the next one starts. All operate on the same exclusive root.
        unsafe {
            NirOptimization::Scalarize.run(s);
            half::lower(s);
            v3d_optimize_nir(null_mut(), s);
            self.gather();
        }
    }

    pub fn compute(&mut self, compiler: &Compiler<'_>) {
        let s = self.raw();
        let info = s.cast::<ShaderPrefix>();
        // SAFETY: The compute root remains at this address through lowering.
        // Read the final shared byte count and workgroup shape after both
        // layout passes, before inserting the zero-initialization stores.
        unsafe {
            self.separate();
            if (*info).workgroup_flags & ShaderPrefix::EXPLICIT_LAYOUT == 0 {
                NirOptimization::LowerSharedTypes.run(s);
            }
            NirOptimization::LowerSharedIo.run(s);
            let shared = (*info).shared;
            let fixed = (*info).workgroup_flags & ShaderPrefix::VARIABLE_SIZE == 0;
            if shared != 0 && fixed && !(*info).workgroup.contains(&0) {
                // The GPU clears each workgroup in 16-byte stores.
                let size = shared.wrapping_add(15) & !15;
                (*info).shared = size;
                NirOptimization::ZeroShared(size).run(s);
            }
            NirOptimization::LowerComputeValues.run(s);
            self.lower(Pass::GroupBase);
            NirOptimization::LowerVariables.run(s);
            NirOptimization::LowerSystemValues.run(s);
        }
        self.stored(compiler, Self::optimize);
    }

    pub fn fragment(
        &mut self,
        compiler: &Compiler<'_>,
        targets: &Targets<'_>,
        samples: &Samples,
    ) -> FragmentKey {
        self.lower(Pass::Samples(samples.msaa));
        self.stored(compiler, Self::render);
        let outputs = self.outputs();
        let key = targets.key(outputs, samples);
        if !samples.msaa && outputs & (1 << 3) != 0 {
            self.lower(Pass::SampleMask);
        }
        if samples.alpha_to_one && !key.alpha_to_one {
            self.lower(Pass::Alpha);
        }
        let clamp = targets.clamp_mask();
        if clamp != 0 {
            self.lower(Pass::Clamp(clamp));
        }
        key
    }

    pub fn predict(&self, key: &FragmentKey) -> Inputs {
        let mut result = Inputs {
            valid: false,
            n: 0,
            slots: [0; 64],
        };
        let mut vars = Array::<Input>::new();
        for input in self.input_variables() {
            if !vars.push(input) {
                return result;
            }
        }
        // Match nir_to_vir.c's ntq_setup_fs_inputs. Point coordinates,
        // gl_FragCoord and the implicit primitive id consume no ldvary slots.
        let vars = vars.items();
        vars.sort_unstable_by_key(|v| (v.driver, v.fraction));
        for v in vars {
            if matches!(v.location, 0 | 25)
                || (v.location == 21 && !key.has_gs)
                || ((4..=11).contains(&v.location)
                    && key.point_sprite_mask & (1 << (v.location - 4)) != 0)
            {
                continue;
            }
            for j in 0..v.length {
                let (offset, first, count) = if v.compact {
                    (j / 4, v.fraction + j % 4, 1)
                } else {
                    (j, v.fraction, v.elements)
                };
                for k in 0..count {
                    let Some(dst) = result.slots.get_mut(result.n as usize) else {
                        return result;
                    };
                    let slot = (v.location as u32).wrapping_add(offset);
                    *dst = ((slot << 2) + first + k) as u8;
                    result.n += 1;
                }
            }
        }
        result.valid = true;
        result
    }
}

mod geometry;
mod half;
pub use half::{Alu as NirAlu, half_to_float};
mod intrinsics;
mod variables;
#[cfg(any(feature = "diagnostic", native_command_list, native_prepared_test))]
pub(crate) use variables::set_variable_interpolation;
pub use variables::{
    make_temporary, set_variable_location, set_variable_smooth, shader_outputs, variable_location,
    variable_mode, variable_type, variable_width,
};

#[cfg(native_prepared_test)]
mod prepared_test;
