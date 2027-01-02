//! NIR pass ordering and conversion traversal. The native file instantiates Mesa's
//! NIR_PASS macros and generated builders against the installed headers.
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

// Mesa 26.3.2 compiler/nir/nir.h and compiler/shader_info.h. Only read
// the checked fields. Mesa owns every list, flag and bitfield in between.
#[repr(C)]
struct ShaderPrefix {
    _variables: [MaybeUninit<u64>; 5],
    options: *const c_void,
    _info: [MaybeUninit<u64>; 12],
    outputs_written: u64,
}

/// # Safety
/// Retain a live Mesa shader while reading its static compiler options.
pub unsafe fn shader_options(shader: *const c_void) -> *const c_void {
    // SAFETY: Only the checked options slot of the live shader is read.
    unsafe { (*shader.cast::<ShaderPrefix>()).options }
}

const _: () = {
    assert!(size_of::<ShaderPrefix>() == 152 && align_of::<ShaderPrefix>() == 8);
    assert!(
        offset_of!(ShaderPrefix, options) == 40 && offset_of!(ShaderPrefix, outputs_written) == 144
    );
};

#[repr(C)]
#[derive(Clone, Copy)]
struct Input {
    location: i32,
    driver: u32,
    fraction: u32,
    length: u32,
    elements: u32,
    compact: bool,
}

const _: () = {
    assert!(size_of::<Input>() == 24 && align_of::<Input>() == 4);
    assert!(offset_of!(Input, location) == 0 && offset_of!(Input, driver) == 4);
    assert!(offset_of!(Input, fraction) == 8 && offset_of!(Input, length) == 12);
    assert!(offset_of!(Input, elements) == 16 && offset_of!(Input, compact) == 20);
};

type Raw = *mut c_void;

// Mesa 26.3.2 compiler/nir/nir.h. Read only the initialized channel
// count and width. All definition use lists remain owned by Mesa.
#[repr(C, align(8))]
struct Definition {
    _state: [MaybeUninit<u8>; 20],
    components: u8,
    bits: u8,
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
    emit: unsafe extern "C" fn(&mut Builder),
    end: unsafe extern "C" fn(&mut Builder),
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
    assert!(size_of::<Definition>() == 24 && align_of::<Definition>() == 8);
    assert!(offset_of!(Definition, components) == 20 && offset_of!(Definition, bits) == 21);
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
    fn pectin_nir_debug(nir: *mut c_void, dump: bool) -> u32;
    fn pectin_nir_stage(nir: *mut c_void) -> i32;
    fn nir_shader_replace(destination: *mut c_void, source: *mut c_void);
    fn pectin_nir_separate(nir: *mut c_void);
    fn pectin_nir_varyings(nir: *mut c_void);
    fn pectin_nir_initializers(nir: *mut c_void);
    fn pectin_nir_temporaries(nir: *mut c_void);
    fn pectin_nir_locals(nir: *mut c_void);
    fn pectin_nir_split_copies(nir: *mut c_void);
    fn pectin_nir_lower_copies(nir: *mut c_void);
    fn pectin_nir_ssa(nir: *mut c_void);
    fn pectin_nir_system(nir: *mut c_void);
    fn pectin_nir_elements(nir: *mut c_void);
    fn pectin_nir_remove_dead(nir: *mut c_void);
    fn pectin_nir_locations(nir: *mut c_void);
    fn pectin_nir_lower_io(nir: *mut c_void);
    fn pectin_nir_scalar(nir: *mut c_void);
    fn pectin_nir_gather(nir: *mut c_void);
    fn pectin_nir_explicit(nir: *mut c_void) -> bool;
    fn pectin_nir_shared_types(nir: *mut c_void);
    fn pectin_nir_shared_io(nir: *mut c_void);
    fn pectin_nir_shared(nir: *mut c_void, variable: *mut bool, sizes: *mut u32) -> u32;
    fn pectin_nir_zero_shared(nir: *mut c_void, size: u32);
    fn pectin_nir_compute_values(nir: *mut c_void);
    fn pectin_nir_next_input(
        nir: *mut c_void,
        previous: *mut c_void,
        input: *mut Input,
    ) -> *mut c_void;
}

// Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}. The NIR_PASS
// macro retains the original metadata, validation, clone and print hooks.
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

type Visitor = unsafe extern "C" fn(*mut Builder, Raw, Raw) -> bool;

// SAFETY: The pinned nir_builder.h callbacks take the same builder, a
// pointer to the visited instruction or intrinsic, and the caller's data.
// mfv3d_shader_abi.c invokes Mesa's macros with the checked metadata values.
unsafe extern "C" {
    fn pectin_shader_instructions(
        shader: Raw,
        callback: Visitor,
        preserved: NirMetadata,
        data: Raw,
    ) -> bool;
    fn pectin_shader_intrinsics(shader: Raw, callback: Visitor, data: Raw) -> bool;
}

impl NirPass {
    /// # Safety
    /// Hold an exclusive, valid Mesa shader for this synchronous traversal.
    /// The visitor may edit or remove only the current instruction, insert
    /// instructions at a valid cursor, and report whether it made changes.
    /// Do not retain the builder or instruction, reenter this visit or unwind.
    pub unsafe fn run<F>(self, shader: Raw, mut visit: F) -> bool
    where
        F: FnMut(&mut Builder, Raw) -> bool,
    {
        /// # Safety
        /// Called only by Mesa for one live instruction while run owns F.
        unsafe extern "C" fn invoke<F: FnMut(&mut Builder, Raw) -> bool>(
            builder: *mut Builder,
            instruction: Raw,
            data: Raw,
        ) -> bool {
            // SAFETY: Mesa lends the function's private builder and calls
            // synchronously with this exact visitor, one instruction at a time.
            unsafe { (&mut *data.cast::<F>())(&mut *builder, instruction) }
        }
        let data = (&raw mut visit).cast();
        // SAFETY: The borrowed shader and visitor stay live until the full
        // traversal, metadata updates and validation hooks are complete.
        unsafe {
            match self {
                Self::Intrinsics => pectin_shader_intrinsics(shader, invoke::<F>, data),
                Self::Instructions(metadata) => {
                    pectin_shader_instructions(shader, invoke::<F>, metadata, data)
                }
            }
        }
    }
}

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
        unsafe { pectin_nir_stage(self.raw()) }
    }

    fn outputs(&self) -> u64 {
        // SAFETY: Mesa initializes this shader's output mask before use.
        unsafe { (*self.raw().cast::<ShaderPrefix>()).outputs_written }
    }

    pub fn point_size(&self) -> bool {
        self.outputs() & (1 << 12) != 0
    }

    pub fn debug(&mut self, dump: bool) -> u32 {
        // SAFETY: The exclusive shader is valid for the optional flag update.
        unsafe { pectin_nir_debug(self.raw(), dump) }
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
            pectin_nir_separate(s);
            pectin_nir_varyings(s);
            pectin_nir_initializers(s);
            if self.stage() == Stage::Vertex.mesa_stage() {
                // Vertex inputs and outputs share VPM space, so stores must
                // follow loads. Split whole clip-array copies for SSA.
                pectin_nir_temporaries(s);
                pectin_nir_locals(s);
                pectin_nir_split_copies(s);
            }
            pectin_nir_ssa(s);
            pectin_nir_system(s);
            pectin_nir_elements(s);
            if self.stage() == Stage::Fragment.mesa_stage() {
                pectin_nir_remove_dead(s);
                pectin_nir_locations(s);
                pectin_nir_lower_io(s);
            } else {
                // v3d_compile lowers vertex IO itself.
                pectin_nir_locations(s);
            }
        }
        self.optimize();
    }

    fn optimize(&mut self) {
        let s = self.raw();
        // SAFETY: Each synchronous pass consumes its own traversal before
        // the next one starts. All operate on the same exclusive root.
        unsafe {
            pectin_nir_scalar(s);
            half::lower(s);
            v3d_optimize_nir(null_mut(), s);
            pectin_nir_gather(s);
        }
    }

    pub fn compute(&mut self, compiler: &Compiler<'_>) {
        let s = self.raw();
        let mut variable = false;
        let mut sizes = [0; 3];
        // SAFETY: Caller supplies a compute entrypoint. The workgroup accessor
        // writes exactly three sizes. Builder macros retain no array pointers.
        unsafe {
            pectin_nir_separate(s);
            if !pectin_nir_explicit(s) {
                pectin_nir_shared_types(s);
            }
            pectin_nir_shared_io(s);
            let shared = pectin_nir_shared(s, &mut variable, sizes.as_mut_ptr());
            if shared != 0 && !variable && !sizes.contains(&0) {
                // The GPU clears each workgroup in 16-byte stores. The CPU
                // does not map the shared BO or synchronize a memset.
                pectin_nir_zero_shared(s, shared.wrapping_add(15) & !15);
            }
            pectin_nir_compute_values(s);
            self.lower(Pass::GroupBase);
            pectin_nir_ssa(s);
            pectin_nir_system(s);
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
        let mut previous = null_mut();
        loop {
            let mut input = MaybeUninit::uninit();
            // SAFETY: The immutable shader owns each cursor until this walk
            // ends. A null initial cursor starts at the first variable.
            previous = unsafe { pectin_nir_next_input(self.raw(), previous, input.as_mut_ptr()) };
            if previous.is_null() {
                break;
            }
            // SAFETY: A non-null cursor initializes all fields of the record.
            if !vars.push(unsafe { input.assume_init() }) {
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
pub use half::Alu as NirAlu;
mod intrinsics;

#[cfg(native_prepared_test)]
mod prepared_test;
