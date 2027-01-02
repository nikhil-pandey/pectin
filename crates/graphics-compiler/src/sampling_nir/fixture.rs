//! Offline shader ownership shared by the Mesa comparison workloads.
#[cfg(any(native_coarsen_test, native_variant_test))]
pub(crate) mod workgroup;

use super::{Alu, Def, Ptr};
use core::ffi::{CStr, c_char};
#[cfg(any(native_texture_test, native_variant_test))]
use pectin_graphics_air::compiler::TextureInstruction;

// Bind the shader lifetime only when the stationary builder is borrowed.
#[repr(transparent)]
pub(crate) struct Fixture {
    pub(crate) nir: Ptr,
}

// SAFETY: compiler_abi.c supplies the fixture's builder as a single pointer.
unsafe extern "C" {
    pub(crate) fn pectin_fixture_device() -> Ptr;
    fn pectin_texture_fixture_create(name: *const c_char, fragment: bool) -> Fixture;
    pub(crate) fn pectin_texture_fixture_shader(nir: Ptr, label: *const c_char) -> Ptr;
    fn pectin_texture_fixture_destroy(nir: Ptr);
    #[cfg(any(native_coarsen_test, native_texture_test))]
    pub(crate) fn pectin_fixture_clone(source: Ptr) -> Fixture;
    #[link_name = "pectin_fixture_slice_formats"]
    pub(crate) safe static MESA_SLICE_FORMATS: [u32; 17];
    #[cfg(any(native_texture_test, native_variant_test))]
    fn nir_tex_instr_create(shader: Ptr, count: u32) -> *mut TextureInstruction;
    #[cfg(native_texture_test)]
    safe static pectin_fixture_undef:
        for<'a> unsafe extern "C" fn(Alu<'a>, u32, u32) -> Option<Def<'a>>;
    #[cfg(native_variant_test)]
    safe static pectin_fixture_ivec2:
        for<'a> unsafe extern "C" fn(Alu<'a>, i32, i32) -> Option<Def<'a>>;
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

    #[cfg(native_variant_test)]
    pub(crate) fn ivec2(self, x: i32, y: i32) -> Def<'a> {
        // SAFETY: The live builder receives two integer constants.
        unsafe { pectin_fixture_ivec2(self, x, y) }.expect("variant coordinate")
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
        // SAFETY: The process owns the active offline device. Mesa copies
        // the shader name and allocates the stationary builder and cursor.
        unsafe { pectin_texture_fixture_create(name.as_ptr(), fragment) }
    }

    pub(crate) fn alu(&self) -> Alu<'_> {
        Alu {
            nir: self.nir,
            shader: core::marker::PhantomData,
        }
    }

    pub(crate) fn shader(&self, label: Option<&CStr>) -> Ptr {
        // SAFETY: The shader is live until drop. The optional label remains
        // valid through synchronous validation.
        unsafe {
            pectin_texture_fixture_shader(self.nir, label.map_or(core::ptr::null(), CStr::as_ptr))
        }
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
        // SAFETY: The fixture owns this builder and its shader exclusively.
        unsafe { pectin_texture_fixture_destroy(self.nir) }
    }
}

// SAFETY: The Mesa inline builders in compiler_abi.c take a live fixture
// cursor and operands from its shader. The fixture retains every definition.
unsafe extern "C" {
    pub(crate) fn pectin_fixture_local_id<'a>(b: Ptr) -> Def<'a>;
    pub(crate) fn pectin_fixture_group_id<'a>(b: Ptr) -> Def<'a>;
    pub(crate) fn nir_push_else(b: Ptr, guard: Ptr) -> Ptr;
    pub(crate) fn pectin_fixture_barrier(b: Ptr);
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_shared(b: Ptr, shared: u32);
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_shared_size(b: Ptr) -> u32;
    pub(crate) fn nir_if_phi<'a>(b: Ptr, x: Def<'a>, y: Def<'a>) -> Def<'a>;
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_eq<'a>(b: Ptr, x: Def<'a>, y: Def<'a>) -> super::Pred<'a>;
    pub(crate) fn pectin_fixture_ne_zero<'a>(b: Ptr, x: Def<'a>) -> super::Pred<'a>;
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_u8_to_u32<'a>(b: Ptr, x: Def<'a>) -> Def<'a>;
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_i16_to_i32<'a>(b: Ptr, x: Def<'a>) -> Def<'a>;
    #[cfg(native_texture_test)]
    pub(crate) fn pectin_fixture_store_shared(b: Ptr, value: Def<'_>, address: Def<'_>);
}
