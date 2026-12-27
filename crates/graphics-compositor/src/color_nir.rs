//! Mesa 26.3.2's inline NIR builders, supplied by graphics/compositor/color_nir.h.
#![allow(
    unsafe_code,
    reason = "borrow opaque Mesa pointers and call the native inline builder table"
)]

use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::offset_of;

type Ptr = *mut c_void;
type Shader<'a> = PhantomData<fn(&'a ()) -> &'a ()>;

// Keep each definition bound to its shader. In particular, NIR's one-bit
// predicates must never reach a floating-point immediate builder.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Def<'a>(Ptr, Shader<'a>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Pred<'a>(Ptr, Shader<'a>);

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Builder<'a> {
    nir: Ptr,
    ops: &'a Ops<'a>,
}

// SAFETY: The order and signatures match COLOR_BUILDERS in color_nir.h.
// The table has static storage. The builder and all NIR definitions are
// borrowed only for the synchronous call, without creating Rust references
// to Mesa's mutable objects.
macro_rules! builders {
    ($($slot:literal $name:ident($($arg:ident: $ty:ty),*) -> $out:ident;)*) => {
        #[repr(C)]
        struct Ops<'a> {
            $($name: unsafe extern "C" fn(Ptr, $($ty),*) -> Ptr,)*
            offsets: Offsets,
        }

        const _: () = {
            $(assert!(offset_of!(Ops, $name) == 8 * $slot);)*
        };

        impl<'a> Builder<'a> {
            $(
                pub(crate) fn $name(self, $($arg: $ty),*) -> $out<'a> {
                    // SAFETY: Only the entry points below construct handles. Operands
                    // are from this builder, indices, masks and UBO widths are checked
                    // by the C adapter. Mesa broadcasts scalars for vector ALU ops.
                    let result = unsafe { (self.ops.$name)(self.nir, $($arg),*) };
                    assert!(!result.is_null());
                    $out(result, PhantomData)
                }
            )*
        }
    };
}

builders! {
    0 param(n: u32, offset: u32) -> Def;
    1 channel(v: Def<'a>, index: u32) -> Def;
    2 channels(v: Def<'a>, mask: u32) -> Def;
    3 imm_float(value: f32) -> Def;
    4 imm_vec3(x: f32, y: f32, z: f32) -> Def;
    5 vec3(x: Def<'a>, y: Def<'a>, z: Def<'a>) -> Def;
    6 vec4(x: Def<'a>, y: Def<'a>, z: Def<'a>, w: Def<'a>) -> Def;
    7 fabs(x: Def<'a>) -> Def;
    8 fneg(x: Def<'a>) -> Def;
    9 fsat(x: Def<'a>) -> Def;
    10 frcp(x: Def<'a>) -> Def;
    11 fsqrt(x: Def<'a>) -> Def;
    12 flog2(x: Def<'a>) -> Def;
    13 fexp2(x: Def<'a>) -> Def;
    14 fpow(x: Def<'a>, y: Def<'a>) -> Def;
    15 fmin(x: Def<'a>, y: Def<'a>) -> Def;
    16 fmax(x: Def<'a>, y: Def<'a>) -> Def;
    17 fmul(x: Def<'a>, y: Def<'a>) -> Def;
    18 fdiv(x: Def<'a>, y: Def<'a>) -> Def;
    19 fadd(x: Def<'a>, y: Def<'a>) -> Def;
    20 fsub(x: Def<'a>, y: Def<'a>) -> Def;
    21 fdot3(x: Def<'a>, y: Def<'a>) -> Def;
    22 flrp(x: Def<'a>, y: Def<'a>, t: Def<'a>) -> Def;
    23 fadd_imm(x: Def<'a>, y: f64) -> Def;
    24 fmul_imm(x: Def<'a>, y: f64) -> Def;
    25 flt(x: Def<'a>, y: Def<'a>) -> Pred;
    26 flt_imm(x: Def<'a>, y: f64) -> Pred;
    27 fgt_imm(x: Def<'a>, y: f64) -> Pred;
    28 fge_imm(x: Def<'a>, y: f64) -> Pred;
    29 feq_imm(x: Def<'a>, y: f64) -> Pred;
    30 ieq_imm(x: Def<'a>, y: u64) -> Pred;
    31 ine_imm(x: Def<'a>, y: u64) -> Pred;
    32 iand(x: Pred<'a>, y: Pred<'a>) -> Pred;
    33 bcsel(cond: Pred<'a>, x: Def<'a>, y: Def<'a>) -> Def;
    34 pack_half_2x16(x: Def<'a>) -> Def;
    35 pack_half_2x16_split(x: Def<'a>, y: Def<'a>) -> Def;
    36 unpack_half_2x16(x: Def<'a>) -> Def;
}

#[repr(C)]
pub(crate) struct Offsets {
    pub blend: u32,
    pub bvcm: u32,
    pub bvcm_ok: u32,
    pub sdf_k: u32,
    pub tf: u32,
    pub hk: u32,
}

impl<'a> Builder<'a> {
    pub(crate) fn offsets(self) -> &'a Offsets {
        &self.ops.offsets
    }
}

const _: () = {
    assert!(size_of::<Builder>() == 16 && align_of::<Builder>() == 8);
    assert!(offset_of!(Builder, nir) == 0 && offset_of!(Builder, ops) == 8);
    assert!(size_of::<Ops>() == 320 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, offsets.blend) == 296);
    assert!(offset_of!(Ops, offsets.bvcm) == 300);
    assert!(offset_of!(Ops, offsets.bvcm_ok) == 304);
    assert!(offset_of!(Ops, offsets.sdf_k) == 308);
    assert!(offset_of!(Ops, offsets.tf) == 312);
    assert!(offset_of!(Ops, offsets.hk) == 316);
};

// SAFETY: Each export is the sole definition of its color_nir.h declaration.
macro_rules! export {
    ($name:ident($b:ident, $($arg:ident: $ty:ty),*) => $body:expr) => {
        /// # Safety
        /// Supply an exclusive live nir_builder, the immutable color_ops table
        /// and live 32-bit definitions of the declared widths from that shader.
        /// Only the second texture outside MIX may be null. No pointer is retained.
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name<'a>($b: Builder<'a>, $($arg: $ty),*) -> Def<'a> {
            $body
        }
    };
}

export!(pectin_color_opcodes(b, rgb: Def<'a>, program: u32, block: u32) =>
    b.opcodes(rgb, program, block));
export!(pectin_color_program(b, rgba: Def<'a>, program: u32, block: u32, premultiplied: bool, clamp: bool) =>
    b.program(rgba, program, block, premultiplied, clamp));
export!(pectin_color_vcm(b, offset: u32, rgba: Def<'a>, scale: Def<'a>, clamp: bool) =>
    b.vcm(offset, rgba, scale, clamp));
export!(pectin_color_texfn(b, tf: u32, rgba: Def<'a>, t: Def<'a>, other: Def<'a>) =>
    b.texfn(tf, rgba, t, (!other.0.is_null()).then_some(other)));
export!(pectin_color_round(b, rgba: Def<'a>) => b.round_rgba(rgba));
export!(pectin_color_blend(b, sb: u32, src: Def<'a>, dst: Def<'a>, raw: bool) =>
    b.blend(sb, src, dst, raw));
