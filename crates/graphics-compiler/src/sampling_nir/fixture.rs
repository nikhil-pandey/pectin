//! Offline shader ownership shared by the Mesa comparison workloads.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h,nir_builder_opcodes_h.py}.
//! src/compiler/shader_info.h, Copyright © 2016 Intel Corporation.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
#[cfg(any(native_coarsen_test, native_variant_test))]
pub(crate) mod workgroup;

use super::{Alu, Def, Ptr};
use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char};
use core::mem::{MaybeUninit, offset_of};
#[cfg(any(native_texture_test, native_variant_test))]
use pectin_graphics_air::compiler::TextureInstruction;
use pectin_graphics_v3d::compiler::Builder;

// The shader and its allocations stay in Mesa. The builder is stationary
// while borrowed by an Alu. Insertion changes its cursor through that borrow.
pub(crate) struct Fixture {
    builder: UnsafeCell<Builder>,
}

#[repr(C, align(8))]
struct ShaderPrefix {
    _header: [MaybeUninit<u8>; 364],
    shared: u32,
    _flags: [MaybeUninit<u8>; 8],
    workgroup: [u16; 3],
}

const _: () = {
    assert!(size_of::<ShaderPrefix>() == 384 && align_of::<ShaderPrefix>() == 8);
    assert!(offset_of!(ShaderPrefix, shared) == 364);
    assert!(offset_of!(ShaderPrefix, workgroup) == 376);
};

// SAFETY: compiler_abi.c checks these shader fields and the inline
// operations. V3D verifies the builder returned by value from Mesa.
unsafe extern "C" {
    pub(crate) fn pectin_fixture_device() -> Ptr;
    fn ralloc_free(shader: Ptr);
    safe static pectin_sample_inline_validate_shader: unsafe extern "C" fn(Ptr, *const c_char);
    #[cfg(any(native_coarsen_test, native_texture_test))]
    fn nir_shader_clone(parent: Ptr, shader: Ptr) -> Ptr;
    #[cfg(any(native_coarsen_test, native_texture_test))]
    safe static pectin_sample_inline_shader_get_entrypoint: unsafe extern "C" fn(Ptr) -> Ptr;
    #[cfg(any(native_coarsen_test, native_texture_test))]
    safe static pectin_sample_inline_builder_create: unsafe extern "C" fn(Ptr) -> Builder;
    #[cfg(native_texture_test)]
    fn nir_progress(progress: bool, implementation: Ptr, preserved: u32) -> bool;
    #[link_name = "pectin_fixture_slice_formats"]
    pub(crate) safe static MESA_SLICE_FORMATS: [u32; 17];
    #[cfg(any(native_texture_test, native_variant_test))]
    fn nir_tex_instr_create(shader: Ptr, count: u32) -> *mut TextureInstruction;
    #[cfg(native_texture_test)]
    safe static pectin_fixture_undef:
        for<'a> unsafe extern "C" fn(Alu<'a>, u32, u32) -> Option<Def<'a>>;
}

#[cfg(any(native_texture_test, native_variant_test))]
pub(crate) struct Texture {
    pub(crate) opcode: u32,
    pub(crate) dimension: u32,
    pub(crate) array: bool,
    pub(crate) shadow: bool,
    pub(crate) slot: u32,
    pub(crate) sampler: u32,
    pub(crate) result: u32,
    pub(crate) coordinates: u32,
    pub(crate) component: u32,
}

#[cfg(any(native_texture_test, native_variant_test))]
pub(crate) struct Detached<'a> {
    builder: Alu<'a>,
    instruction: *mut TextureInstruction,
    capacity: u32,
}

#[cfg(any(native_texture_test, native_variant_test))]
impl Texture {
    pub(crate) fn create(self, builder: Alu<'_>, capacity: u32) -> Detached<'_> {
        // SAFETY: The private shader owns this unlinked texture. The
        // fixtures deliberately include rejected dimensions and widths.
        let instruction = unsafe {
            let t = nir_tex_instr_create(builder.shader_ptr(), capacity);
            assert!(!t.is_null());
            (*t).source_count = 0;
            (*t).opcode = self.opcode;
            (*t).dimension = self.dimension;
            (*t).array = self.array;
            (*t).shadow = self.shadow;
            (*t).texture = self.slot;
            (*t).sampler = self.sampler;
            (*t).destination = self.result as u8;
            (*t).coordinates = self.coordinates;
            (*t).set_component(self.component);
            t
        };
        Detached {
            builder,
            instruction,
            capacity,
        }
    }
}

#[cfg(any(native_texture_test, native_variant_test))]
impl<'a> Detached<'a> {
    pub(crate) fn source(&mut self, kind: u32, value: Def<'a>) {
        // SAFETY: The detached instruction exclusively owns the unused
        // source slot. Source tags match the pinned Mesa constants.
        unsafe {
            let t = &mut *self.instruction;
            assert!(t.source_count < self.capacity);
            t.append(kind, value.0.as_ptr());
        }
    }

    #[cfg(native_texture_test)]
    pub(crate) fn raw(&self) -> Ptr {
        self.instruction.cast()
    }

    pub(crate) fn insert(self, count: u32) -> Def<'a> {
        // SAFETY: Only initialized source slots are counted. Consume the
        // detached owner once when linking this 32-bit definition.
        let raw = unsafe { (*self.instruction).insert(self.builder.nir, count) };
        Def(
            core::ptr::NonNull::new(raw).unwrap(),
            core::marker::PhantomData,
        )
    }
}

impl<'a> Alu<'a> {
    #[cfg(native_texture_test)]
    pub(super) fn undef(self, count: u32) -> Def<'a> {
        // The five-lane TMU probe checks the compiler rejection.
        assert!((1..=5).contains(&count));
        // SAFETY: Emit a 32-bit scalar or vector into this live shader.
        unsafe { pectin_fixture_undef(self, count, 32) }.expect("texture operand")
    }

    pub(crate) fn imageblock_store(self, sources: [Def<'a>; 5], format: u32, coherent: bool) {
        // SAFETY: The five inputs belong to this compute shader. The final
        // table entry deliberately tests an unsupported subpass format.
        unsafe {
            pectin_graphics_air::compiler::fixture_image_store(
                self.nir,
                sources.map(|x| x.0.as_ptr()),
                9,
                false,
                format,
                36,
                coherent,
            );
        }
    }

    #[cfg(native_texture_test)]
    pub(super) fn store_texel(self, sources: [Def<'a>; 5], dim: u32, array: bool, ty: u32) -> Ptr {
        let format = match ty {
            160 => 24,
            34 => 20,
            _ => 16,
        };
        // SAFETY: The five 32-bit operands share one shader. The four-lane
        // format matches the original image store and has no access flags.
        unsafe {
            pectin_graphics_air::compiler::fixture_image_store(
                self.nir,
                sources.map(|x| x.0.as_ptr()),
                dim,
                array,
                format,
                ty as u8,
                false,
            )
        }
    }
}

impl Fixture {
    pub(crate) fn new(name: &CStr, fragment: bool) -> Self {
        let stage = if fragment { 4 } else { 5 };
        // SAFETY: All three workloads hold an offline device and its GLSL
        // type reference. Drop consumes exactly the root of this new shader.
        let b = unsafe { Builder::for_stage(pectin_fixture_device(), stage, name) };
        Self {
            builder: UnsafeCell::new(b),
        }
    }

    pub(crate) fn compute(name: &CStr, shared: u32, physical: u32) -> Self {
        let fixture = Self::new(name, false);
        let shader = fixture.shader(None).cast::<ShaderPrefix>();
        // SAFETY: Set the compute metadata before emitting any instructions.
        unsafe {
            (*shader).shared = shared;
            (*shader).workgroup = [physical as u16, 1, 1];
        }
        fixture
    }

    #[cfg(native_texture_test)]
    pub(super) fn set_shared(&self, bytes: u32) {
        // SAFETY: The fixture owns the compute shader until drop.
        unsafe { (*self.shader(None).cast::<ShaderPrefix>()).shared = bytes };
    }

    #[cfg(native_texture_test)]
    pub(super) fn shared(&self) -> u32 {
        // SAFETY: Hoisting has completed and the shader is still live.
        unsafe { (*self.shader(None).cast::<ShaderPrefix>()).shared }
    }

    pub(crate) fn alu(&self) -> Alu<'_> {
        Alu {
            nir: self.builder.get().cast(),
            shader: core::marker::PhantomData,
        }
    }

    pub(crate) fn shader(&self, label: Option<&CStr>) -> Ptr {
        let shader = self.alu().shader_ptr();
        if let Some(label) = label {
            // SAFETY: The label and the complete shader remain live for
            // Mesa's synchronous validation in the selected build mode.
            unsafe { pectin_sample_inline_validate_shader(shader, label.as_ptr()) };
        }
        shader
    }

    #[cfg(any(native_coarsen_test, native_texture_test))]
    pub(crate) fn duplicate(&self) -> Self {
        // SAFETY: The source is a complete compute shader. The clone has
        // an independent ralloc root and a fresh builder on its entrypoint.
        unsafe {
            let shader = nir_shader_clone(core::ptr::null_mut(), self.shader(None));
            let entry = pectin_sample_inline_shader_get_entrypoint(shader);
            Self {
                builder: UnsafeCell::new(pectin_sample_inline_builder_create(entry)),
            }
        }
    }

    /// Run the fixture's plain instruction pass outside NIR_PASS debug hooks.
    ///
    /// # Safety
    /// Edit only the current instruction and preserve saved successors.
    /// Never retain the temporary builder or reenter the pass.
    #[cfg(native_texture_test)]
    pub(super) unsafe fn run<'a>(&'a self, mut visit: impl FnMut(Alu<'a>, Ptr) -> bool) -> bool {
        let mut progress = false;
        // SAFETY: The shader retains all functions and the current builder
        // stays in place through every callback and metadata update.
        unsafe {
            for implementation in crate::nir_ffi::functions(self.shader(None)) {
                let mut builder = pectin_sample_inline_builder_create(implementation);
                let alu = Alu {
                    nir: (&raw mut builder).cast(),
                    shader: core::marker::PhantomData,
                };
                let mut changed = false;
                for instr in crate::nir_ffi::instructions(implementation) {
                    changed |= visit(alu, instr);
                }
                progress |= nir_progress(changed, implementation, 0);
            }
        }
        progress
    }

    #[cfg(any(native_coarsen_test, native_texture_test))]
    pub(crate) fn serialize(self, label: Option<&CStr>) -> Vec<u8> {
        // SAFETY: No pass is active. The fixture owns the complete shader.
        unsafe { serialize(self.shader(label)) }
    }
}

/// # Safety
/// Keep the complete, idle shader live for the duration of serialization.
pub(crate) unsafe fn serialize(shader: Ptr) -> Vec<u8> {
    // SAFETY: The caller keeps the shader idle for this synchronous read.
    let bytes = unsafe { pectin_graphics_v3d::compiler::serialize_nir(shader) }.unwrap();
    assert!(!bytes.is_empty() && bytes.len() <= isize::MAX as usize);
    bytes.to_vec()
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: Every borrowed definition has expired. This shader
        // owns the complete ralloc tree and the Rust builder owns no memory.
        unsafe { ralloc_free(self.shader(None)) }
    }
}

#[repr(C)]
struct Barrier {
    _reserved: i32,
    execution: u32,
    memory: u32,
    semantics: u32,
    modes: u32,
}

#[repr(C)]
struct SharedStore {
    _reserved: i32,
    base: i32,
    access: u32,
    mask: u32,
    align_mul: u32,
    align_offset: u32,
}

const _: () = {
    assert!(size_of::<Barrier>() == 20 && align_of::<Barrier>() == 4);
    assert!(offset_of!(Barrier, _reserved) == 0 && offset_of!(Barrier, execution) == 4);
    assert!(offset_of!(Barrier, memory) == 8 && offset_of!(Barrier, semantics) == 12);
    assert!(offset_of!(Barrier, modes) == 16);
    assert!(size_of::<SharedStore>() == 24 && align_of::<SharedStore>() == 4);
    assert!(offset_of!(SharedStore, _reserved) == 0 && offset_of!(SharedStore, base) == 4);
    assert!(offset_of!(SharedStore, access) == 8 && offset_of!(SharedStore, mask) == 12);
    assert!(
        offset_of!(SharedStore, align_mul) == 16 && offset_of!(SharedStore, align_offset) == 20
    );
};

// SAFETY: compiler_abi.c verifies the generated by-value operands and
// exports the addresses of Mesa's static inline builders.
unsafe extern "C" {
    pub(crate) fn nir_push_else(b: Ptr, guard: Ptr) -> Ptr;
    pub(crate) fn nir_if_phi<'a>(b: Ptr, x: Def<'a>, y: Def<'a>) -> Def<'a>;
    safe static pectin_fixture_barrier: unsafe extern "C" fn(Alu<'_>, Barrier) -> Ptr;
    safe static pectin_fixture_store_shared:
        for<'a> unsafe extern "C" fn(Alu<'a>, Def<'a>, Def<'a>, SharedStore) -> Ptr;
}

impl<'a> Alu<'a> {
    pub(super) fn shared_barrier(self, synchronize: bool) {
        const WORKGROUP: u32 = 4;
        let barrier = Barrier {
            _reserved: 0,
            execution: if synchronize { WORKGROUP } else { 0 },
            memory: WORKGROUP,
            semantics: 3,   // NIR_MEMORY_ACQ_REL
            modes: 1 << 24, // nir_var_mem_shared
        };
        // SAFETY: The fixture holds a live compute shader at this cursor.
        unsafe { pectin_fixture_barrier(self, barrier) };
    }

    pub(crate) fn store_shared(
        self,
        value: Def<'a>,
        address: Def<'a>,
        base: i32,
        align_mul: u32,
        align_offset: u32,
        mask: u32,
    ) {
        assert!(align_mul.is_power_of_two() && align_offset < align_mul);
        let indices = SharedStore {
            _reserved: 0,
            base,
            access: 0,
            mask,
            align_mul,
            align_offset,
        };
        // SAFETY: Both operands belong to the current compute fixture.
        unsafe { pectin_fixture_store_shared(self, value, address, indices) };
    }
}
