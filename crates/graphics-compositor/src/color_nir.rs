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
    ($($slot:literal $name:ident($($arg:ident: $ty:ty),*) -> $out:ident $(if $check:expr)?;)*) => {
        #[repr(C)]
        struct Ops<'a> {
            $($name: unsafe extern "C" fn(Ptr, $($ty),*) -> Ptr,)*
            demote_if: unsafe extern "C" fn(Ptr, Pred<'a>),
            offsets: Offsets,
        }

        const _: () = {
            $(assert!(offset_of!(Ops, $name) == 8 * $slot);)*
        };

        impl<'a> Builder<'a> {
            $(
                pub(crate) fn $name(self, $($arg: $ty),*) -> $out<'a> {
                    $(assert!($check);)?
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
    37 imm_int(x: i32) -> Def;
    38 imm_vec4(x: f32, y: f32, z: f32, w: f32) -> Def;
    39 vec2(x: Def<'a>, y: Def<'a>) -> Def;
    40 f2i32(x: Def<'a>) -> Def;
    41 i2f32(x: Def<'a>) -> Def;
    42 u2f32(x: Def<'a>) -> Def;
    43 ffloor(x: Def<'a>) -> Def;
    44 fdot4(x: Def<'a>, y: Def<'a>) -> Def;
    45 iadd(x: Def<'a>, y: Def<'a>) -> Def;
    46 isub(x: Def<'a>, y: Def<'a>) -> Def;
    47 imul(x: Def<'a>, y: Def<'a>) -> Def;
    48 imin(x: Def<'a>, y: Def<'a>) -> Def;
    49 imax(x: Def<'a>, y: Def<'a>) -> Def;
    50 umin(x: Def<'a>, y: Def<'a>) -> Def;
    51 iadd_bits(x: Def<'a>, y: u64) -> Def;
    52 iand_imm(x: Def<'a>, mask: u64) -> Def;
    53 ishl_imm(x: Def<'a>, bits: u32) -> Def if bits < 32;
    54 ushr_imm(x: Def<'a>, bits: u32) -> Def if bits < 32;
    55 ushr(x: Def<'a>, shift: Def<'a>) -> Def;
    56 ult(x: Def<'a>, y: Def<'a>) -> Pred;
    57 ilt_imm(x: Def<'a>, y: u64) -> Pred;
    58 ige(x: Def<'a>, y: Def<'a>) -> Pred;
    59 ior(x: Pred<'a>, y: Pred<'a>) -> Pred;
    60 unpack_unorm_4x8(x: Def<'a>) -> Def;
    61 texture_load(slot: u32, n: u32, offset: Def<'a>) -> Def;
    62 texture_txl(xy: Def<'a>) -> Def;
    63 tlb_color(target: u32, component: u32) -> Def;
    64 fge(x: Def<'a>, y: Def<'a>) -> Pred;
    65 fneu(x: Def<'a>, y: Def<'a>) -> Pred;
    66 ddx(x: Def<'a>) -> Def;
    67 ddy(x: Def<'a>) -> Def;
}

#[repr(C)]
pub(crate) struct Offsets {
    pub blend: u32,
    pub bvcm: u32,
    pub bvcm_ok: u32,
    pub sdf_k: u32,
    pub tf: u32,
    pub hk: u32,
    pub tex: u32,
    pub alpha_off: u32,
    pub alpha_pitch: u32,
    pub ycc: u32,
    pub ycc2p: u32,
    pub next: u32,
    pub next_mix: u32,
    pub blur_crop: u32,
    pub st: u32,
    pub vcm: u32,
    pub vcm_ok: u32,
    pub param_stride: u32,
}

impl<'a> Builder<'a> {
    pub(crate) fn demote_if(self, predicate: Pred<'a>) {
        // SAFETY: The predicate belongs to this builder. The adapter checks
        // Mesa's scalar boolean requirement before inserting the intrinsic.
        unsafe { (self.ops.demote_if)(self.nir, predicate) };
    }

    // Mesa masks its unsigned immediate down to the operand width.
    pub(crate) fn iadd_imm(self, x: Def<'a>, delta: i32) -> Def<'a> {
        self.iadd_bits(x, delta as u64)
    }

    pub(crate) fn offsets(self) -> &'a Offsets {
        &self.ops.offsets
    }
}

const _: () = {
    assert!(size_of::<Builder>() == 16 && align_of::<Builder>() == 8);
    assert!(offset_of!(Builder, nir) == 0 && offset_of!(Builder, ops) == 8);
    assert!(size_of::<Ops>() == 624 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, demote_if) == 544);
    assert!(offset_of!(Ops, offsets.blend) == 552);
    assert!(offset_of!(Ops, offsets.bvcm) == 556);
    assert!(offset_of!(Ops, offsets.bvcm_ok) == 560);
    assert!(offset_of!(Ops, offsets.sdf_k) == 564);
    assert!(offset_of!(Ops, offsets.tf) == 568);
    assert!(offset_of!(Ops, offsets.hk) == 572);
    assert!(offset_of!(Ops, offsets.tex) == 576);
    assert!(offset_of!(Ops, offsets.alpha_off) == 580);
    assert!(offset_of!(Ops, offsets.alpha_pitch) == 584);
    assert!(offset_of!(Ops, offsets.ycc) == 588);
    assert!(offset_of!(Ops, offsets.ycc2p) == 592);
    assert!(offset_of!(Ops, offsets.next) == 596);
    assert!(offset_of!(Ops, offsets.next_mix) == 600);
    assert!(offset_of!(Ops, offsets.blur_crop) == 604);
    assert!(offset_of!(Ops, offsets.st) == 608);
    assert!(offset_of!(Ops, offsets.vcm) == 612);
    assert!(offset_of!(Ops, offsets.vcm_ok) == 616);
    assert!(offset_of!(Ops, offsets.param_stride) == 620);
};

// SAFETY: Each export is the sole definition of its color_nir.h declaration.
macro_rules! export {
    ($name:ident($b:ident, $($arg:ident: $ty:ty),*) => $body:expr) => {
        /// # Safety
        /// Supply an exclusive live nir_builder, the immutable color_ops table
        /// and live 32-bit definitions of the declared widths from that shader.
        /// UV pairs have two components. Other coordinates, one and alpha
        /// are scalar. Texture slots are 0 or 1. Only the second texture
        /// outside MIX and an unused destination may be null.
        /// No pointer is retained.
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

export!(pectin_texture_fetch(b, slot: u32, format: i32, x: Def<'a>, y: Def<'a>, w: Def<'a>, h: Def<'a>, pitch: Def<'a>, zero: bool) =>
    b.texture(slot, format).level(w, h, pitch).fetch(x, y, zero));
export!(pectin_texture_bilinear(b, slot: u32, format: i32, s: Def<'a>, t: Def<'a>, w: Def<'a>, h: Def<'a>, pitch: Def<'a>) =>
    b.texture(slot, format).level(w, h, pitch).cs_bilinear(s, t));
export!(pectin_texture_sample(b, slot: u32, format: i32, uv: Def<'a>, linear: bool, ycc_texels: bool, next: bool) =>
    b.texture(slot, format).sample(uv, linear, ycc_texels, next));
export!(pectin_texture_blur(b, uv: Def<'a>) => b.blur_sample(uv));
export!(pectin_texture_dst(b, xr: bool, f16: bool, xr2p: bool, xr1p: bool, raw: bool) =>
    b.tlb_dst(xr, f16, xr2p, xr1p, raw));
export!(pectin_texture_box(b, u: Def<'a>, v: Def<'a>, radius: Def<'a>) => b.vblur_box(u, v, radius));

export!(pectin_fragment_footprint(b, coordinate: Def<'a>) => b.footprint(coordinate));
export!(pectin_fragment_stages(b, key: u64, program0: u32, program1: u32, color: Def<'a>,
    uv0: Def<'a>, uv1: Def<'a>, one: Def<'a>, alpha: Def<'a>, dst: Def<'a>) =>
    crate::fragment::Fragment {
        builder: b,
        key,
        programs: [program0, program1],
        color,
        uv: [uv0, uv1],
        one,
        alpha,
        destination: (!dst.0.is_null()).then_some(dst),
    }.build());
