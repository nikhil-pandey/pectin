//! Shader operations from graphics/compositor/color_nir.h at a7a38fee.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h,nir_builder_opcodes_h.py}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{Builder, Def, Half, Pred, Ptr, Variable};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};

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
    pub(super) fn shape(self) -> (u32, u32) {
        let def = self.0.cast::<Definition>();
        // SAFETY: The shader keeps both fields initialized through emission.
        unsafe { ((*def).components.into(), (*def).bits.into()) }
    }
}

impl Pred<'_> {
    pub(super) fn scalar(self) {
        require(Def(self.0, PhantomData).shape() == (1, 1));
    }
}

// SAFETY: compositor_abi.c checks the definition and opcode layout. Mesa
// owns each operand for the duration of the synchronous builder calls.
unsafe extern "C" {
    safe fn abort() -> !;
    fn nir_build_alu1(b: Ptr, op: u32, x: Ptr) -> Ptr;
    fn nir_build_alu2(b: Ptr, op: u32, x: Ptr, y: Ptr) -> Ptr;
    fn nir_build_alu3(b: Ptr, op: u32, x: Ptr, y: Ptr, z: Ptr) -> Ptr;
    fn nir_build_alu4(b: Ptr, op: u32, x: Ptr, y: Ptr, z: Ptr, w: Ptr) -> Ptr;

    safe static pectin_color_inline_channel: unsafe extern "C" fn(Ptr, Ptr, u32) -> Ptr;
    safe static pectin_color_inline_channels: unsafe extern "C" fn(Ptr, Ptr, u16) -> Ptr;
}

// Keep the original aborts active even when Mesa is built with NDEBUG.
pub(super) fn require(valid: bool) {
    if !valid {
        abort();
    }
}

// Mirror the generated ALU builders with the opcode ID and arity from
// the same Mesa build. Predicate handles stay distinct from numeric ones.
macro_rules! alu {
    ($build:ident, $($op:ident($($arg:ident: $ty:ty),*) -> $out:ident;)*) => {
        impl<'a> Builder<'a> {
            $(
                pub(crate) fn $op(self, $($arg: $ty),*) -> $out<'a> {
                    // SAFETY: The generated opcode is a static 32-bit value.
                    unsafe extern "C" {
                        #[link_name = concat!("pectin_color_op_", stringify!($op))]
                        safe static OPCODE: u32;
                    }
                    // SAFETY: Every handle borrows the same shader as this builder.
                    let result = unsafe { $build(self.nir, OPCODE, $($arg.0),*) };
                    assert!(!result.is_null());
                    $out(result, PhantomData)
                }
            )*
        }
    };
}

alu! { nir_build_alu1,
    fabs(x: Def<'a>) -> Def;
    fneg(x: Def<'a>) -> Def;
    fsat(x: Def<'a>) -> Def;
    frcp(x: Def<'a>) -> Def;
    fsqrt(x: Def<'a>) -> Def;
    flog2(x: Def<'a>) -> Def;
    fexp2(x: Def<'a>) -> Def;
    pack_half_2x16(x: Def<'a>) -> Def;
    unpack_half_2x16(x: Def<'a>) -> Def;
    f2i32(x: Def<'a>) -> Def;
    i2f32(x: Def<'a>) -> Def;
    u2f32(x: Def<'a>) -> Def;
    ffloor(x: Def<'a>) -> Def;
    unpack_unorm_4x8(x: Def<'a>) -> Def;
    f2u32(x: Def<'a>) -> Def;
    b2i32(x: Pred<'a>) -> Def;
}

alu! { nir_build_alu2,
    fpow(x: Def<'a>, y: Def<'a>) -> Def;
    fmin(x: Def<'a>, y: Def<'a>) -> Def;
    fmax(x: Def<'a>, y: Def<'a>) -> Def;
    fmul(x: Def<'a>, y: Def<'a>) -> Def;
    fdiv(x: Def<'a>, y: Def<'a>) -> Def;
    fadd(x: Def<'a>, y: Def<'a>) -> Def;
    fsub(x: Def<'a>, y: Def<'a>) -> Def;
    fdot3(x: Def<'a>, y: Def<'a>) -> Def;
    flt(x: Def<'a>, y: Def<'a>) -> Pred;
    iand(x: Pred<'a>, y: Pred<'a>) -> Pred;
    pack_half_2x16_split(x: Def<'a>, y: Def<'a>) -> Def;
    vec2(x: Def<'a>, y: Def<'a>) -> Def;
    fdot4(x: Def<'a>, y: Def<'a>) -> Def;
    iadd(x: Def<'a>, y: Def<'a>) -> Def;
    isub(x: Def<'a>, y: Def<'a>) -> Def;
    imul(x: Def<'a>, y: Def<'a>) -> Def;
    imin(x: Def<'a>, y: Def<'a>) -> Def;
    imax(x: Def<'a>, y: Def<'a>) -> Def;
    umin(x: Def<'a>, y: Def<'a>) -> Def;
    ushr(x: Def<'a>, shift: Def<'a>) -> Def;
    ult(x: Def<'a>, y: Def<'a>) -> Pred;
    ige(x: Def<'a>, y: Def<'a>) -> Pred;
    ior(x: Pred<'a>, y: Pred<'a>) -> Pred;
    fge(x: Def<'a>, y: Def<'a>) -> Pred;
    fneu(x: Def<'a>, y: Def<'a>) -> Pred;
    ilt(x: Def<'a>, y: Def<'a>) -> Pred;
    umax(x: Def<'a>, y: Def<'a>) -> Def;
    ishl(x: Def<'a>, y: Def<'a>) -> Def;
    ieq(x: Def<'a>, y: Def<'a>) -> Pred;
    bit_and(x: Def<'a>, y: Def<'a>) -> Def;
    bit_or(x: Def<'a>, y: Def<'a>) -> Def;
}

alu! { nir_build_alu3,
    vec3(x: Def<'a>, y: Def<'a>, z: Def<'a>) -> Def;
    flrp(x: Def<'a>, y: Def<'a>, t: Def<'a>) -> Def;
    bcsel(cond: Pred<'a>, x: Def<'a>, y: Def<'a>) -> Def;
}

alu! { nir_build_alu4,
    vec4(x: Def<'a>, y: Def<'a>, z: Def<'a>, w: Def<'a>) -> Def;
}

macro_rules! inline {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $out:ident $(where $check:expr)?;)*) => {
        impl<'a> Builder<'a> {
            $(
                pub(crate) fn $name(self, $($arg: $ty),*) -> $out<'a> {
                    // SAFETY: compositor_abi.c publishes the static inline Mesa
                    // function. Builder, Def and Pred are transparent pointers.
                    unsafe extern "C" {
                        #[link_name = concat!("pectin_color_inline_", stringify!($name))]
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

inline! {
    imm_float(value: f32) -> Def;
    imm_vec3(x: f32, y: f32, z: f32) -> Def;
    fadd_imm(x: Def<'a>, y: f64) -> Def;
    fmul_imm(x: Def<'a>, y: f64) -> Def;
    flt_imm(x: Def<'a>, y: f64) -> Pred;
    fgt_imm(x: Def<'a>, y: f64) -> Pred;
    fge_imm(x: Def<'a>, y: f64) -> Pred;
    feq_imm(x: Def<'a>, y: f64) -> Pred;
    ieq_imm(x: Def<'a>, y: u64) -> Pred;
    ine_imm(x: Def<'a>, y: u64) -> Pred;
    imm_int(x: i32) -> Def;
    imm_vec4(x: f32, y: f32, z: f32, w: f32) -> Def;
    iadd_bits(x: Def<'a>, y: u64) -> Def;
    iand_imm(x: Def<'a>, mask: u64) -> Def;
    ishl_imm(x: Def<'a>, bits: u32) -> Def where assert!(bits < 32);
    ushr_imm(x: Def<'a>, bits: u32) -> Def where assert!(bits < 32);
    ilt_imm(x: Def<'a>, y: u64) -> Pred;
    ddx(x: Def<'a>) -> Def;
    ddy(x: Def<'a>) -> Def;
    imm_bool(value: bool) -> Pred;
    ior_imm(x: Def<'a>, mask: u64) -> Def;
    f2f16_rtne(x: Def<'a>) -> Half;
    f2f32(x: Half<'a>) -> Def;
    ige_imm(x: Def<'a>, y: u64) -> Pred;
    load(var: Variable<'a>) -> Def;
}

impl<'a> Builder<'a> {
    pub(crate) fn channel(self, v: Def<'a>, index: u32) -> Def<'a> {
        require(index < v.shape().0);
        // SAFETY: The lane is in range for this live definition.
        let result = unsafe { pectin_color_inline_channel(self.nir, v.0, index) };
        assert!(!result.is_null());
        Def(result, PhantomData)
    }

    pub(crate) fn pred_channel(self, v: Pred<'a>, index: u32) -> Pred<'a> {
        let result = self.channel(Def(v.0, PhantomData), index);
        Pred(result.0, PhantomData)
    }

    pub(crate) fn channels(self, v: Def<'a>, mask: u32) -> Def<'a> {
        require(mask != 0 && mask >> v.shape().0 == 0);
        // SAFETY: The nonempty mask selects only live lanes, at most 16.
        let result = unsafe { pectin_color_inline_channels(self.nir, v.0, mask as u16) };
        assert!(!result.is_null());
        Def(result, PhantomData)
    }
}
