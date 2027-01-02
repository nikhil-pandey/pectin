//! NIR primitives from native/air_nir_abi.c at f91ef24f.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h,nir_builder_opcodes_h.py}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{Builder, Def, Pred};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};

type Ptr = *mut c_void;

// The shader retains the definition. Only read its initialized channel
// count and bit width. The links and divergence flags remain opaque.
#[repr(C, align(8))]
struct Definition {
    _opaque: [MaybeUninit<u8>; 20],
    components: u8,
    bits: u8,
}

const _: () = {
    assert!(size_of::<Definition>() == 24 && align_of::<Definition>() == 8);
    assert!(offset_of!(Definition, components) == 20 && offset_of!(Definition, bits) == 21);
};

impl Def<'_> {
    pub(crate) fn components(self) -> u32 {
        // SAFETY: This initialized definition remains live for the shader borrow.
        unsafe { (*self.0.cast::<Definition>()).components.into() }
    }

    pub(crate) fn bits(self) -> u32 {
        // SAFETY: This initialized definition remains live for the shader borrow.
        unsafe { (*self.0.cast::<Definition>()).bits.into() }
    }
}

impl Pred<'_> {
    pub(crate) fn components(self) -> u32 {
        self.def().components()
    }
}

// SAFETY: air_math_abi.c checks the definition and opcode layout. Mesa
// owns each operand for the duration of the synchronous builder calls.
unsafe extern "C" {
    safe fn abort() -> !;
    pub(super) fn nir_build_alu1(b: Ptr, op: u32, x: Ptr) -> Ptr;
    pub(super) fn nir_build_alu2(b: Ptr, op: u32, x: Ptr, y: Ptr) -> Ptr;
    pub(super) fn nir_build_alu3(b: Ptr, op: u32, x: Ptr, y: Ptr, z: Ptr) -> Ptr;
    pub(super) fn nir_build_alu4(b: Ptr, op: u32, x: Ptr, y: Ptr, z: Ptr, w: Ptr) -> Ptr;
    safe static pectin_air_inline_iadd_imm: unsafe extern "C" fn(Ptr, Ptr, u64) -> Ptr;
    safe static pectin_air_inline_imul_imm: unsafe extern "C" fn(Ptr, Ptr, u64) -> Ptr;
}

// Keep the original aborts active even when Mesa is built with NDEBUG.
fn require(valid: bool) {
    if !valid {
        abort();
    }
}

// Typed Rust names can share one Mesa opcode or inline address.
macro_rules! mesa_name {
    ($name:ident) => {
        stringify!($name)
    };
    ($name:ident, $symbol:ident) => {
        stringify!($symbol)
    };
}

// Mirror the generated ALU builders with the opcode ID and arity from
// the same Mesa build. Predicate handles stay distinct from numeric ones.
macro_rules! alu {
    ($build:ident, $($op:ident$(=> $symbol:ident)?($($arg:ident: $ty:ty),*) -> $out:ident $(where $check:expr)?;)*) => {
        impl<'a> Builder<'a> {
            $(
                pub(crate) fn $op(self, $($arg: $ty),*) -> $out<'a> {
                    // SAFETY: The generated opcode is a static 32-bit value.
                    unsafe extern "C" {
                        #[link_name = concat!("pectin_air_op_", mesa_name!($op$(, $symbol)?))]
                        safe static OPCODE: u32;
                    }
                    $($check;)?
                    // SAFETY: Every handle borrows the same shader as this builder.
                    let result = unsafe { $crate::nir::primitives::$build(self.0, OPCODE, $($arg.0),*) };
                    assert!(!result.is_null());
                    $out(result, core::marker::PhantomData)
                }
            )*
        }
    };
}

alu! { nir_build_alu1,
    b2f32(x: Pred<'a>) -> Def;
    u2f32(x: Def<'a>) -> Def;
    i2f32(x: Def<'a>) -> Def;
    inot(x: Pred<'a>) -> Pred;
}

alu! { nir_build_alu2,
    iand(x: Pred<'a>, y: Pred<'a>) -> Pred;
    ior(x: Def<'a>, y: Def<'a>) -> Def;
    ishl(x: Def<'a>, y: Def<'a>) -> Def;
    ushr(x: Def<'a>, y: Def<'a>) -> Def;
    uge(x: Def<'a>, y: Def<'a>) -> Pred;
    ilt(x: Def<'a>, y: Def<'a>) -> Pred;
    fmul(x: Def<'a>, y: Def<'a>) -> Def;
    fmax(x: Def<'a>, y: Def<'a>) -> Def;
}

alu! { nir_build_alu3,
    flrp(x: Def<'a>, y: Def<'a>, t: Def<'a>) -> Def;
    bcsel(cond: Pred<'a>, x: Def<'a>, y: Def<'a>) -> Def;
}

alu! { nir_build_alu4,
    vec4(x: Def<'a>, y: Def<'a>, z: Def<'a>, w: Def<'a>) -> Def;
}

// Generated intrinsic index records start with Mesa's reserved int.
// Check the offsets against the corresponding assertions in air_math_abi.c.
#[cfg(not(test))]
macro_rules! indices {
    ($name:ident, $bytes:literal, $($field:ident: $ty:ty => $offset:literal),+ $(,)?) => {
        #[derive(Default)]
        #[repr(C)]
        struct $name {
            _reserved: i32,
            $($field: $ty,)+
        }

        const _: () = {
            assert!(size_of::<$name>() == $bytes && align_of::<$name>() == 4);
            assert!(core::mem::offset_of!($name, _reserved) == 0);
            $(assert!(core::mem::offset_of!($name, $field) == $offset);)+
        };
    };
}

macro_rules! inline {
    ($($name:ident$(=> $symbol:ident)?($($arg:ident: $ty:ty),*) -> $out:ident $(where $check:expr)?;)*) => {
        impl<'a> Builder<'a> {
            $(
                pub(crate) fn $name(self, $($arg: $ty),*) -> $out<'a> {
                    // SAFETY: air_math_abi.c publishes the static inline Mesa
                    // function. Handles are transparent shader pointers.
                    unsafe extern "C" {
                        #[link_name = concat!("pectin_air_inline_", mesa_name!($name$(, $symbol)?))]
                        safe static EMIT: for<'a> unsafe extern "C" fn(Builder<'a>, $($ty),*) -> $out<'a>;
                    }
                    $($check;)?
                    // SAFETY: Handles are invariant in this shader's scope.
                    let result = unsafe { EMIT(self, $($arg),*) };
                    assert!(!result.0.is_null());
                    result
                }
            )*
        }
    };
}

#[cfg(not(test))]
inline! {
    imm_vec2(x: f32, y: f32) -> Def;
    load_sample_id() -> Def;
    load_sample_mask_in() -> Def;
    load_front_face(bits: u32) -> Def where assert_eq!(bits, 1);
    load_vertex_id() -> Def;
    load_instance_id() -> Def;
    load_base_instance() -> Def;
    load_base_vertex() -> Def;
    interp_deref_at_offset(width: u32, bits: u32, deref: Def<'a>, offset: Def<'a>) -> Def
        where assert!((1..=4).contains(&width) && bits == 32);
}

inline! {
    imm_false() -> Pred;
    imm_vec3(x: f32, y: f32, z: f32) -> Def;
    fmul_imm(x: Def<'a>, value: f64) -> Def where assert!(x.float_width());
    isub_imm(value: u64, x: Def<'a>) -> Def;
    iand_imm(x: Def<'a>, value: u64) -> Def;
    ieq_imm(x: Def<'a>, value: u64) -> Pred;
    uge_imm(x: Def<'a>, value: u64) -> Pred;
    ult_imm(x: Def<'a>, value: u64) -> Pred;
    ishl_imm(x: Def<'a>, bits: u32) -> Def;
    ushr_imm(x: Def<'a>, bits: u32) -> Def;
    channel(x: Def<'a>, index: u32) -> Def where require(index < x.components());
    ubitfield_extract_imm(x: Def<'a>, offset: u32, width: u32) -> Def where
        require(offset < 32 && width <= 32 - offset);
    ibitfield_extract_imm(x: Def<'a>, offset: u32, width: u32) -> Def where
        require(offset < 32 && width <= 32 - offset);
}

impl<'a> Builder<'a> {
    pub(crate) fn imm_float(self, value: f32) -> Def<'a> {
        self.imm_float_n(value.into(), 32)
    }

    pub(crate) fn iadd_imm(self, x: Def<'a>, value: i64) -> Def<'a> {
        // SAFETY: Preserve the signed input's conversion to Mesa's unsigned
        // immediate. The left operand is a live numeric definition.
        let raw = unsafe { pectin_air_inline_iadd_imm(self.0, x.0, value as u64) };
        assert!(!raw.is_null());
        Def(raw, PhantomData)
    }

    pub(crate) fn imul_imm(self, x: Def<'a>, value: i64) -> Def<'a> {
        // SAFETY: The builder owns the operand. Keep its immediate's bits.
        let raw = unsafe { pectin_air_inline_imul_imm(self.0, x.0, value as u64) };
        assert!(!raw.is_null());
        Def(raw, PhantomData)
    }

    pub(crate) fn vec3(self, x: Def<'a>, y: Def<'a>, z: Def<'a>) -> Def<'a> {
        self.vector(&[x, y, z])
    }

    pub(crate) fn replicate3(self, scalar: Def<'a>) -> Def<'a> {
        require(scalar.components() == 1);
        self.vector(&[scalar; 3])
    }

    pub(crate) fn insert_alpha(self, color: Def<'a>, alpha: Def<'a>) -> Def<'a> {
        require(color.components() == 4 && alpha.components() == 1);
        self.vector_insert_imm(color, alpha, 3)
    }
}
