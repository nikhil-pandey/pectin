//! Builder and blob reader for the standalone Mesa shader workloads.
//! Mesa 26.3.2 src/compiler/nir/{nir_builder.h,nir_serialize.h} and src/util/blob.h.
//! See third_party/licenses/mesa.txt.
#![allow(
    unsafe_code,
    reason = "Borrowed Mesa compiler options and owned NIR shader roots"
)]

pub use crate::shader::builder::Builder;
#[cfg(feature = "diagnostic")]
use crate::shader::builder::compiler_options;
use core::ffi::CStr;
#[cfg(any(feature = "diagnostic", native_command_list, native_prepared_test))]
use core::ffi::c_void;

#[repr(u32)]
#[derive(Clone, Copy)]
pub enum Stage {
    #[cfg(any(native_command_list, feature = "diagnostic"))]
    Vertex = 0,
    #[cfg(any(native_command_list, native_prepared_test, feature = "diagnostic"))]
    Fragment = 4,
    Compute = 5,
}

const _: () = assert!(size_of::<Stage>() == 4);

impl Builder {
    /// # Safety
    /// Hold a GLSL type reference until all shader operations finish.
    /// Consume the returned shader exactly once after using this builder.
    pub unsafe fn new(stage: Stage, name: &CStr) -> Self {
        // SAFETY: The fixture provides an active Mesa stage and type table.
        unsafe { Self::for_stage(stage as u32, name) }
    }
}

#[cfg(any(feature = "diagnostic", native_command_list, native_prepared_test))]
mod variables {
    use super::*;
    use crate::shader::builder::glsl_type_builtin_uint;
    #[cfg(feature = "diagnostic")]
    use crate::shader::builder::{glsl_array_type, nir_variable_create};

    // SAFETY: compiler/glsl_types.h and compiler/nir/nir.h. The two GLSL
    // singleton symbols are opaque here. Only their addresses are passed to
    // Mesa. The native fixture checks the mode IDs.
    unsafe extern "C" {
        static glsl_type_builtin_float: u8;
        fn glsl_vec_type(components: u32) -> *const c_void;
    }

    impl Builder {
        /// Create a scalar uint (width zero) or a float scalar or vector.
        ///
        /// # Safety
        /// Retain the shader and use a valid GLSL width, slot and interpolation
        /// for its stage. Finish using the variable before releasing its root.
        pub unsafe fn variable(
            &self,
            name: &CStr,
            input: bool,
            width: u32,
            slot: u32,
            interpolation: Option<u32>,
        ) -> *mut c_void {
            // SAFETY: The shader and type table are live. Mesa owns the
            // variable. UINT32_MAX leaves the stage's original default intact.
            unsafe {
                let ty = match width {
                    0 => (&raw const glsl_type_builtin_uint).cast(),
                    1 => (&raw const glsl_type_builtin_float).cast(),
                    _ => glsl_vec_type(width),
                };
                let var = self.varying(input, ty, name.as_ptr());
                crate::shader::set_variable_location(var, slot as i32);
                if let Some(mode) = interpolation.filter(|&mode| mode != u32::MAX) {
                    crate::shader::set_variable_interpolation(var, mode);
                }
                var
            }
        }

        /// # Safety
        /// Retain the compute shader and its type table. Access the
        /// returned variable only as an array of this many uints.
        #[cfg(feature = "diagnostic")]
        pub unsafe fn shared(&self, count: u32) -> *mut c_void {
            // SAFETY: Mesa owns the array type and copies the static name.
            unsafe {
                let ty = glsl_array_type((&raw const glsl_type_builtin_uint).cast(), count, 4);
                nir_variable_create(self.shader(), 1 << 24, ty, c"tile".as_ptr())
            }
        }
    }
}

// Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}.
// Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
// SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
#[cfg(any(feature = "diagnostic", native_command_list))]
mod texture {
    use super::Builder;
    use core::ffi::c_void;
    use core::mem::{MaybeUninit, offset_of};

    type Raw = *mut c_void;
    const COORDINATE: u32 = 0;

    // Only Mesa reads the SSA pointer, parent and use links. Keep the
    // complete operand opaque on both sides of the by-value inline calls.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Operand([MaybeUninit<Raw>; 4]);

    #[repr(C)]
    struct Source {
        operand: Operand,
        kind: u32,
    }

    #[repr(C)]
    struct Texture {
        _instruction: [MaybeUninit<u64>; 4],
        definition: [MaybeUninit<u64>; 3],
        dimension: u32,
        destination: u8,
        opcode: u32,
        sources: *mut Source,
        _count: MaybeUninit<u32>,
        coordinates: u32,
        _flags: [MaybeUninit<u8>; 24],
        texture: u32,
        _array_size: MaybeUninit<u32>,
        sampler: u32,
        _backend: [MaybeUninit<u8>; 12],
    }

    const _: () = {
        assert!(size_of::<Operand>() == 32 && align_of::<Operand>() == 8);
        assert!(size_of::<Source>() == 40 && align_of::<Source>() == 8);
        assert!(offset_of!(Source, operand) == 0 && offset_of!(Source, kind) == 32);
        assert!(size_of::<Texture>() == 136 && align_of::<Texture>() == 8);
        assert!(offset_of!(Texture, _instruction) == 0 && offset_of!(Texture, definition) == 32);
        assert!(offset_of!(Texture, dimension) == 56 && offset_of!(Texture, destination) == 60);
        assert!(offset_of!(Texture, opcode) == 64 && offset_of!(Texture, sources) == 72);
        assert!(offset_of!(Texture, coordinates) == 84);
        assert!(offset_of!(Texture, texture) == 112 && offset_of!(Texture, sampler) == 120);
    };

    // SAFETY: fixture_abi.c checks the instruction and by-value source
    // layouts against the headers providing these inline operations.
    unsafe extern "C" {
        fn nir_tex_instr_create(shader: Raw, count: u32) -> *mut Texture;
        safe static pectin_fixture_tex_src_for_ssa: unsafe extern "C" fn(u32, Raw) -> Source;
        fn nir_def_init(instr: Raw, def: Raw, components: u32, bits: u32);
        fn nir_builder_instr_insert(builder: &mut Builder, instr: Raw);
    }

    impl Builder {
        /// # Safety
        /// Retain this builder's shader and pass a live float2 definition
        /// from it. The resulting float4 belongs to the same shader.
        pub unsafe fn sample(&mut self, uv: Raw) -> Raw {
            const DIMENSION_2D: u32 = 1;
            const SAMPLE: u32 = 0;
            const FLOAT32: u8 = 160;
            // SAFETY: The shader owns the detached instruction and its one
            // source. Insert it only after initializing the float4 result.
            unsafe {
                let tex = nir_tex_instr_create(self.shader(), 1);
                (*tex).dimension = DIMENSION_2D;
                (*tex).opcode = SAMPLE;
                (*tex).destination = FLOAT32;
                (*tex).coordinates = 2;
                (*tex).sampler = 0;
                (*tex).texture = 0;
                (*tex)
                    .sources
                    .write(pectin_fixture_tex_src_for_ssa(COORDINATE, uv));
                let def = (&raw mut (*tex).definition).cast();
                nir_def_init(tex.cast(), def, 4, 32);
                nir_builder_instr_insert(self, tex.cast());
                def
            }
        }
    }

    #[cfg(native_command_list)]
    pub(crate) struct Fetch(*mut Texture);

    #[cfg(native_command_list)]
    impl Builder {
        /// # Safety
        /// Keep the compute shader alive until the final level check.
        pub(crate) unsafe fn fetch(&self) -> Fetch {
            // SAFETY: This single-source instruction stays detached.
            unsafe { Fetch(nir_tex_instr_create(self.shader(), 1)) }
        }
    }

    #[cfg(native_command_list)]
    impl Fetch {
        /// The original texel_fetch.h check stays independent of lowering.
        /// A sampler can select other levels even if its explicit LOD is zero.
        ///
        /// # Safety
        /// Keep the shader alive and supply one of its definitions.
        pub(crate) unsafe fn base_level(&mut self, fetch: bool, lod: bool, value: Raw) -> bool {
            const FETCH: u32 = 4;
            const SAMPLE_LEVEL: u32 = 2;
            const LOD: u32 = 5;
            // SAFETY: The native fixture exposes Mesa's inline operand readers.
            unsafe extern "C" {
                safe static pectin_fixture_tex_instr_src_index:
                    unsafe extern "C" fn(*const Texture, u32) -> i32;
                safe static pectin_fixture_src_num_components: unsafe extern "C" fn(Operand) -> u32;
                safe static pectin_fixture_src_bit_size: unsafe extern "C" fn(Operand) -> u32;
                safe static pectin_fixture_src_is_const: unsafe extern "C" fn(Operand) -> bool;
                safe static pectin_fixture_src_as_uint: unsafe extern "C" fn(Operand) -> u64;
            }
            let tex = self.0;
            let kind = if lod { LOD } else { COORDINATE };
            // SAFETY: Mesa finds the source by its actual kind. Decode
            // only a scalar 32-bit constant from the matching instruction.
            unsafe {
                (*tex).opcode = if fetch { FETCH } else { SAMPLE_LEVEL };
                (*tex)
                    .sources
                    .write(pectin_fixture_tex_src_for_ssa(kind, value));
                if (*tex).opcode != FETCH {
                    return false;
                }
                let index = pectin_fixture_tex_instr_src_index(tex, LOD);
                if index < 0 {
                    return false;
                }
                let src = (*(*tex).sources.add(index as usize)).operand;
                pectin_fixture_src_num_components(src) == 1
                    && pectin_fixture_src_bit_size(src) == 32
                    && pectin_fixture_src_is_const(src)
                    && pectin_fixture_src_as_uint(src) as u32 == 0
            }
        }
    }
}

// Mesa 26.3.2 src/compiler/nir/nir_builder_opcodes_h.py, © 2015 Broadcom.
// SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
#[cfg(any(feature = "diagnostic", native_byte_dot))]
mod memory {
    use super::Builder;
    use crate::shader::ShaderPrefix;
    use core::ffi::c_void;
    type Raw = *mut c_void;

    // Each generated argument record starts with an unused int. Zero the
    // omitted fields as in Mesa's designated-initializer macros.
    macro_rules! indices {
        ($name:ident, $bytes:literal, $($field:ident => $offset:literal),+) => {
            #[derive(Default)]
            #[repr(C)]
            struct $name {
                _reserved: i32,
                $($field: u32,)+
            }

            const _: () = {
                assert!(size_of::<$name>() == $bytes && align_of::<$name>() == 4);
                $(assert!(core::mem::offset_of!($name, $field) == $offset);)+
            };
        }
    }

    indices!(Load, 20, access => 4, align_mul => 8, align_offset => 12, offset_shift => 16);
    indices!(Store, 24, write_mask => 4, access => 8, align_mul => 12, align_offset => 16, offset_shift => 20);
    #[cfg(feature = "diagnostic")]
    indices!(Uniform, 24, access => 4, align_mul => 8, align_offset => 12, range_base => 16, range => 20);
    #[cfg(feature = "diagnostic")]
    indices!(Barrier, 20, execution_scope => 4, memory_scope => 8, memory_semantics => 12, memory_modes => 16);

    // SAFETY: fixture_abi.c checks the indices and binds the generated
    // inline builders. Loads return definitions, stores and barriers
    // return their instruction, all owned by the current shader.
    unsafe extern "C" {
        safe static pectin_fixture_build_load_ssbo:
            unsafe extern "C" fn(&mut Builder, u32, u32, Raw, Raw, Load) -> Raw;
        safe static pectin_fixture_build_store_ssbo:
            unsafe extern "C" fn(&mut Builder, Raw, Raw, Raw, Store) -> Raw;
        #[cfg(feature = "diagnostic")]
        safe static pectin_fixture_build_load_ubo:
            unsafe extern "C" fn(&mut Builder, u32, u32, Raw, Raw, Uniform) -> Raw;
        #[cfg(feature = "diagnostic")]
        safe static pectin_fixture_build_barrier:
            unsafe extern "C" fn(&mut Builder, Barrier) -> Raw;
    }

    impl Builder {
        /// # Safety
        /// Own the live compute shader and supply its fixed dimensions.
        pub unsafe fn workgroup(&self, size: [u32; 3]) {
            // SAFETY: The shader adapter verifies all three u16 fields.
            unsafe { (*self.shader().cast::<ShaderPrefix>()).workgroup = size.map(|n| n as u16) };
        }

        /// # Safety
        /// Supply live slot and byte offset definitions in this shader and
        /// the width and alignment of its bound 32-bit SSBO elements.
        pub unsafe fn load_ssbo(&mut self, slot: Raw, offset: Raw, width: u32, align: u32) -> Raw {
            let indices = Load {
                align_mul: align,
                ..Load::default()
            };
            // SAFETY: Mesa copies the indices and borrows both operands.
            unsafe { pectin_fixture_build_load_ssbo(self, width, 32, slot, offset, indices) }
        }

        /// # Safety
        /// Supply definitions in this shader and an aligned destination
        /// with space for all masked components of the 32-bit value.
        pub unsafe fn store_ssbo(
            &mut self,
            value: Raw,
            slot: Raw,
            offset: Raw,
            mask: u32,
            align: u32,
        ) {
            let indices = Store {
                write_mask: mask,
                align_mul: align,
                ..Store::default()
            };
            // SAFETY: The shader owns each operand and the new instruction.
            unsafe { pectin_fixture_build_store_ssbo(self, value, slot, offset, indices) };
        }

        /// # Safety
        /// Supply two live definitions in this shader selecting an aligned
        /// 32-bit word in the first sixteen bytes of its uniform buffer.
        #[cfg(feature = "diagnostic")]
        pub unsafe fn uniform(&mut self, slot: Raw, offset: Raw) -> Raw {
            let indices = Uniform {
                align_mul: 4,
                range: 16,
                ..Uniform::default()
            };
            // SAFETY: The UBO remains bound through this scalar access.
            unsafe { pectin_fixture_build_load_ubo(self, 1, 32, slot, offset, indices) }
        }

        /// # Safety
        /// Own a live compute shader at a workgroup-uniform barrier site.
        #[cfg(feature = "diagnostic")]
        pub unsafe fn shared_barrier(&mut self) {
            const WORKGROUP: u32 = 4;
            const ACQUIRE_RELEASE: u32 = 3;
            const SHARED: u32 = 1 << 24;
            let indices = Barrier {
                execution_scope: WORKGROUP,
                memory_scope: WORKGROUP,
                memory_semantics: ACQUIRE_RELEASE,
                memory_modes: SHARED,
                ..Barrier::default()
            };
            // SAFETY: Only workgroup-local shared memory is synchronized.
            unsafe { pectin_fixture_build_barrier(self, indices) };
        }
    }
}

#[cfg(feature = "diagnostic")]
impl crate::diagnostic::Context {
    /// # Safety
    /// Supply trusted NIR bytes from this version of Mesa. Consume the
    /// returned ralloc root exactly once unless deserialization fails.
    pub unsafe fn deserialize(&self, bytes: &[u8]) -> *mut c_void {
        // SAFETY: The diagnostic supplies trusted bytes and retains
        // the type table. V3D's compiler options have static lifetime.
        unsafe { crate::shader::serialization::deserialize(compiler_options(), bytes) }
    }
}
