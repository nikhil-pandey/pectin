//! Mesa NIR operations supplied by graphics/compiler/mfcs_sample.h.
#![allow(
    unsafe_code,
    reason = "Synchronous calls into Mesa's inline NIR builders"
)]

use crate::texture::{Key, format::Format};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::offset_of;
use core::ptr::NonNull;

type Ptr = *mut c_void;
type Context = *const c_void;
type Shader<'a> = PhantomData<fn(&'a ()) -> &'a ()>;

// A definition belongs to one shader. Distinguish one-bit predicates from
// 32-bit scalar/vector operands. Option represents absent sources and lets
// us check for null on allocation failure before using a callback result.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Def<'a>(NonNull<c_void>, Shader<'a>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Pred<'a>(NonNull<c_void>, Shader<'a>);

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Builder<'a> {
    nir: Ptr,
    ops: &'a Ops<'a>,
    lower: Context,
    format: Option<&'a Format>,
    slot: u32,
    size_offset: u32,
}

// SAFETY: Each signature and slot agrees with SAMPLE_BUILDERS. The
// additional slots use the texture helpers in mfcs.c, in the same order.
macro_rules! builders {
    ($($index:literal $name:ident($($arg:ident: $ty:ty),*) -> $out:ident;)*) => {
        #[repr(C)]
        struct Ops<'a> {
            $($name: unsafe extern "C" fn(Ptr, $($ty),*) -> Option<$out<'a>>,)*
            param: unsafe extern "C" fn(Ptr, u32, u32) -> Option<Def<'a>>,
            levels: unsafe extern "C" fn(Ptr, Context, u32) -> Option<Def<'a>>,
            mip: unsafe extern "C" fn(Ptr, Context, u32, Option<Def<'a>>) -> Option<Def<'a>>,
            layers: unsafe extern "C" fn(Ptr, Context, u32, bool, Option<Def<'a>>) -> Option<Def<'a>>,
            offset: unsafe extern "C" fn(Ptr, &Format, Def<'a>, Option<Def<'a>>, Def<'a>, Def<'a>) -> Option<Def<'a>>,
            fetch: unsafe extern "C" fn(Ptr, Context, &Format, u32, Def<'a>, Def<'a>, Def<'a>, Def<'a>, Def<'a>) -> Option<Def<'a>>,
        }

        const _: () = {
            $(assert!(offset_of!(Ops, $name) == 8 * $index);)*
        };

        impl<'a> Builder<'a> {
            $(
                pub(crate) fn $name(self, $($arg: $ty),*) -> $out<'a> {
                    // SAFETY: The entry point borrows this builder, its table and
                    // all definitions for the same shader. Native channel and trim
                    // adapters validate their indices before invoking Mesa.
                    unsafe { (self.ops.$name)(self.nir, $($arg),*) }
                        .expect(concat!("Mesa returned null for ", stringify!($name)))
                }
            )*
        }
    };
}

builders! {
    0 channel(v: Def<'a>, index: u32) -> Def;
    1 trim(v: Def<'a>, index: u32) -> Def;
    2 imm_float(value: f32) -> Def;
    3 imm_int(value: i32) -> Def;
    4 imm_bool(value: bool) -> Pred;
    5 imm_ivec4(x: i32, y: i32, z: i32, w: i32) -> Def;
    6 imm_vec4(x: f32, y: f32, z: f32, w: f32) -> Def;
    7 imm_vec3(x: f32, y: f32, z: f32) -> Def;
    8 vec2(x: Def<'a>, y: Def<'a>) -> Def;
    9 vec3(x: Def<'a>, y: Def<'a>, z: Def<'a>) -> Def;
    10 vec4(x: Def<'a>, y: Def<'a>, z: Def<'a>, w: Def<'a>) -> Def;
    11 fabs(x: Def<'a>) -> Def;
    12 fneg(x: Def<'a>) -> Def;
    13 flog2(x: Def<'a>) -> Def;
    14 f2i32(x: Def<'a>) -> Def;
    15 f2u32(x: Def<'a>) -> Def;
    16 i2f32(x: Def<'a>) -> Def;
    17 u2f32(x: Def<'a>) -> Def;
    18 ffloor(x: Def<'a>) -> Def;
    19 fceil(x: Def<'a>) -> Def;
    20 fround_even(x: Def<'a>) -> Def;
    21 ddx(x: Def<'a>) -> Def;
    22 ddy(x: Def<'a>) -> Def;
    23 b2f32(x: Pred<'a>) -> Def;
    24 inot(x: Pred<'a>) -> Pred;
    25 iand(x: Pred<'a>, y: Pred<'a>) -> Pred;
    26 ior(x: Pred<'a>, y: Pred<'a>) -> Pred;
    27 bcsel(p: Pred<'a>, x: Def<'a>, y: Def<'a>) -> Def;
    28 fmin(x: Def<'a>, y: Def<'a>) -> Def;
    29 fmax(x: Def<'a>, y: Def<'a>) -> Def;
    30 fmul(x: Def<'a>, y: Def<'a>) -> Def;
    31 fdiv(x: Def<'a>, y: Def<'a>) -> Def;
    32 fadd(x: Def<'a>, y: Def<'a>) -> Def;
    33 fsub(x: Def<'a>, y: Def<'a>) -> Def;
    34 fdot(x: Def<'a>, y: Def<'a>) -> Def;
    35 iadd(x: Def<'a>, y: Def<'a>) -> Def;
    36 isub(x: Def<'a>, y: Def<'a>) -> Def;
    37 imin(x: Def<'a>, y: Def<'a>) -> Def;
    38 imax(x: Def<'a>, y: Def<'a>) -> Def;
    39 umin(x: Def<'a>, y: Def<'a>) -> Def;
    40 umax(x: Def<'a>, y: Def<'a>) -> Def;
    41 irem(x: Def<'a>, y: Def<'a>) -> Def;
    42 flrp(x: Def<'a>, y: Def<'a>, t: Def<'a>) -> Def;
    43 fadd_imm(x: Def<'a>, y: f64) -> Def;
    44 fmul_imm(x: Def<'a>, y: f64) -> Def;
    45 iadd_imm(x: Def<'a>, y: u64) -> Def;
    46 imul_imm(x: Def<'a>, y: u64) -> Def;
    47 udiv_imm(x: Def<'a>, y: u64) -> Def;
    48 ishl_imm(x: Def<'a>, y: u32) -> Def;
    49 flt(x: Def<'a>, y: Def<'a>) -> Pred;
    50 feq(x: Def<'a>, y: Def<'a>) -> Pred;
    51 fge(x: Def<'a>, y: Def<'a>) -> Pred;
    52 fneu(x: Def<'a>, y: Def<'a>) -> Pred;
    53 ige(x: Def<'a>, y: Def<'a>) -> Pred;
    54 ilt(x: Def<'a>, y: Def<'a>) -> Pred;
    55 ige_imm(x: Def<'a>, y: u64) -> Pred;
    56 ilt_imm(x: Def<'a>, y: u64) -> Pred;
    57 ieq_imm(x: Def<'a>, y: u64) -> Pred;
    58 ult_imm(x: Def<'a>, y: u64) -> Pred;
    59 fge_imm(x: Def<'a>, y: f64) -> Pred;
}

const _: () = {
    assert!(size_of::<Option<Def>>() == 8 && size_of::<Option<Pred>>() == 8);
    assert!(size_of::<Option<&Format>>() == 8);
    assert!(size_of::<Ops>() == 528 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, param) == 480);
    assert!(offset_of!(Ops, levels) == 488);
    assert!(offset_of!(Ops, mip) == 496);
    assert!(offset_of!(Ops, layers) == 504);
    assert!(offset_of!(Ops, offset) == 512);
    assert!(offset_of!(Ops, fetch) == 520);
    assert!(size_of::<Builder>() == 40 && align_of::<Builder>() == 8);
    assert!(offset_of!(Builder, nir) == 0);
    assert!(offset_of!(Builder, ops) == 8);
    assert!(offset_of!(Builder, lower) == 16);
    assert!(offset_of!(Builder, format) == 24);
    assert!(offset_of!(Builder, slot) == 32);
    assert!(offset_of!(Builder, size_offset) == 36);
    assert!(size_of::<Sample>() == 112 && align_of::<Sample>() == 8);
    assert!(offset_of!(Sample, builder) == 0);
    assert!(offset_of!(Sample, coord) == 40);
    assert!(offset_of!(Sample, offset) == 48);
    assert!(offset_of!(Sample, comparison) == 56);
    assert!(offset_of!(Sample, lod) == 64);
    assert!(offset_of!(Sample, bias) == 72);
    assert!(offset_of!(Sample, minimum) == 80);
    assert!(offset_of!(Sample, sampler) == 88);
    assert!(offset_of!(Sample, dimension) == 104);
    assert!(offset_of!(Sample, array_channel) == 105);
    assert!(offset_of!(Sample, component) == 106);
    assert!(offset_of!(Sample, offset_channels) == 107);
    assert!(offset_of!(Sample, explicit_lod) == 108);
    assert!(offset_of!(Sample, implicit_lod) == 109);
    assert!(offset_of!(Sample, gather) == 110);
    assert!(offset_of!(Sample, query) == 111);
};

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Sample<'a> {
    pub(crate) builder: Builder<'a>,
    pub(crate) coord: Def<'a>,
    pub(crate) offset: Option<Def<'a>>,
    pub(crate) comparison: Option<Def<'a>>,
    pub(crate) lod: Option<Def<'a>>,
    pub(crate) bias: Option<Def<'a>>,
    pub(crate) minimum: Option<Def<'a>>,
    pub(crate) sampler: Key,
    pub(crate) dimension: u8,
    pub(crate) array_channel: u8,
    pub(crate) component: u8,
    pub(crate) offset_channels: u8,
    pub(crate) explicit_lod: bool,
    pub(crate) implicit_lod: bool,
    pub(crate) gather: bool,
    pub(crate) query: bool,
}

impl<'a> Builder<'a> {
    pub(crate) fn format(self) -> &'a Format {
        self.format.expect("only LOD queries can lack a format")
    }

    pub(crate) fn size(self) -> Def<'a> {
        // SAFETY: The adapter computed this two-word parameter offset for this slot.
        unsafe { (self.ops.param)(self.nir, self.size_offset, 2) }
            .expect("Mesa returned null for param")
    }

    pub(crate) fn levels(self) -> Def<'a> {
        // SAFETY: The slot and context belong to the borrowed builder.
        unsafe { (self.ops.levels)(self.nir, self.lower, self.slot) }
            .expect("Mesa returned null for levels")
    }

    pub(crate) fn mip(self, lod: Option<Def<'a>>) -> Def<'a> {
        // SAFETY: The context and mip mask remain live, and a null level means level zero.
        unsafe { (self.ops.mip)(self.nir, self.lower, self.slot, lod) }
            .expect("Mesa returned null for mip")
    }

    pub(crate) fn layers(self, volume: bool, lod: Option<Def<'a>>) -> Def<'a> {
        // SAFETY: The slot is valid for this context. Any level belongs to the same shader.
        unsafe { (self.ops.layers)(self.nir, self.lower, self.slot, volume, lod) }
            .expect("Mesa returned null for layers")
    }

    pub(crate) fn offset(
        self,
        base: Def<'a>,
        layer: Option<Def<'a>>,
        height: Def<'a>,
        pitch: Def<'a>,
    ) -> Def<'a> {
        // SAFETY: The format and operands are live for this builder. A null layer leaves base unchanged.
        unsafe { (self.ops.offset)(self.nir, self.format(), base, layer, height, pitch) }
            .expect("Mesa returned null for offset")
    }

    pub(crate) fn fetch(
        self,
        x: Def<'a>,
        y: Def<'a>,
        width: Def<'a>,
        pitch: Def<'a>,
        base: Def<'a>,
    ) -> Def<'a> {
        // SAFETY: lower_instr checked memory-path support for this format and slot.
        // All operands belong to this shader and remain live through the call.
        unsafe {
            (self.ops.fetch)(
                self.nir,
                self.lower,
                self.format(),
                self.slot,
                x,
                y,
                width,
                pitch,
                base,
            )
        }
        .expect("Mesa returned null for fetch")
    }
}

/// Build one raw-memory texture sample, gather or LOD query.
///
/// # Safety
/// `lower_sample` must provide a fully initialized, immutable request with a
/// live builder, its matching operations table and lower context, and exclusive
/// access to the shader and mip mask during this call. All present definitions
/// must belong to that shader and match the texture operation's operand sizes.
/// The format must come from the format table, or be absent for a query.
/// Callbacks must not unwind. Each non-null result must be a live definition
/// in this shader. An unexpected null result aborts the host process.
// SAFETY: This is the unique export declared by mfcs_sample.h.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn pectin_sample_lower<'a>(sample: &Sample<'a>) -> Def<'a> {
    sample.lower()
}
