//! Mesa NIR operations supplied by graphics/compiler/mfcs_sample.h.
#![allow(
    unsafe_code,
    reason = "Synchronous calls into Mesa's inline NIR builders"
)]

pub(crate) mod imageblock;

use crate::pass::params;
use crate::texture::{Key, format::Format};
use core::cell::Cell;
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::offset_of;
use core::ptr::NonNull;

type Ptr = *mut c_void;
type Context = *const c_void;
type Shader<'a> = PhantomData<fn(&'a ()) -> &'a ()>;

// A definition belongs to one shader. Distinguish one-bit predicates from
// scalar/vector operands. Texture arithmetic uses 32-bit components. Point
// coordinate loads retain their input width. Option lets us check for null
// sources and callback results before using a definition.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Def<'a>(NonNull<c_void>, Shader<'a>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Pred<'a>(NonNull<c_void>, Shader<'a>);

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Alu<'a> {
    nir: Ptr,
    ops: &'a Ops<'a>,
}

// Render attributes need only arithmetic and the parameter block. Texture
// operations additionally borrow their slot and lowering context.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Builder<'a> {
    alu: Alu<'a>,
    lower: Context,
    format: Option<&'a Format>,
    slot: u32,
    size_offset: u32,
    pub(crate) swizzle: u32,
    mip_slot_base: u32,
    pub(crate) render: bool,
    mip_used: Option<&'a Cell<u32>>,
}

impl<'a> core::ops::Deref for Builder<'a> {
    type Target = Alu<'a>;

    fn deref(&self) -> &Self::Target {
        &self.alu
    }
}

// SAFETY: Each signature and slot agrees with SAMPLE_BUILDERS. The
// additional slots use the texture helpers in mfcs.c, in the same order.
macro_rules! builders {
    ($($index:literal $name:ident($($arg:ident: $ty:ty),*) -> $out:ident;)*) => {
        #[repr(C)]
        struct Ops<'a> {
            $($name: unsafe extern "C" fn(Ptr, $($ty),*) -> Option<$out<'a>>,)*
            param: unsafe extern "C" fn(Ptr, u32, u32) -> Option<Def<'a>>,
            constant_zero: unsafe extern "C" fn(Def<'a>) -> bool,
            load: unsafe extern "C" fn(Ptr, Context, u32, u32, Def<'a>, u32) -> Option<Def<'a>>,
            store: unsafe extern "C" fn(Ptr, Def<'a>, Def<'a>, Def<'a>, u32),
            push_if: unsafe extern "C" fn(Ptr, Pred<'a>) -> Ptr,
            pop_if: unsafe extern "C" fn(Ptr, Ptr),
        }

        const _: () = {
            $(assert!(offset_of!(Ops, $name) == 8 * $index);)*
        };

        impl<'a> Alu<'a> {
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
    60 imul(x: Def<'a>, y: Def<'a>) -> Def;
    61 ushr(x: Def<'a>, y: Def<'a>) -> Def;
    62 ixor(x: Def<'a>, y: Def<'a>) -> Def;
    63 bit_and(x: Def<'a>, y: Def<'a>) -> Def;
    64 bit_or(x: Def<'a>, y: Def<'a>) -> Def;
    65 ult(x: Def<'a>, y: Def<'a>) -> Pred;
    66 ushr_imm(x: Def<'a>, y: u32) -> Def;
    67 iand_imm(x: Def<'a>, y: u64) -> Def;
    68 umin_imm(x: Def<'a>, y: u64) -> Def;
    69 ubitfield_extract_imm(x: Def<'a>, offset: u32, bits: u32) -> Def;
    70 ibitfield_extract_imm(x: Def<'a>, offset: u32, bits: u32) -> Def;
    71 mov(x: Def<'a>) -> Def;
    72 unpack_unorm_4x8(x: Def<'a>) -> Def;
    73 unpack_half_2x16(x: Def<'a>) -> Def;
    74 unpack_unorm_2x16(x: Def<'a>) -> Def;
    75 format_unpack_r9g9b9e5(x: Def<'a>) -> Def;
    76 format_unpack_11f11f10f(x: Def<'a>) -> Def;
    77 format_srgb_to_linear(x: Def<'a>) -> Def;
    78 format_linear_to_srgb(x: Def<'a>) -> Def;
    79 fsat(x: Def<'a>) -> Def;
    80 pack_unorm_4x8(x: Def<'a>) -> Def;
    81 pack_unorm_2x16(x: Def<'a>) -> Def;
    82 format_pack_r9g9b9e5(x: Def<'a>) -> Def;
    83 format_pack_11f11f10f(x: Def<'a>) -> Def;
    84 pack_half_2x16_split(x: Def<'a>, y: Def<'a>) -> Def;
    85 mip_load(offset: Def<'a>) -> Def;
    86 ishr(x: Def<'a>, y: Def<'a>) -> Def;
    87 ishr_imm(x: Def<'a>, y: u32) -> Def;
    88 frcp(x: Def<'a>) -> Def;
    89 fsub_imm(x: f64, y: Def<'a>) -> Def;
    90 tile_word(target: Def<'a>) -> Def;
}

impl<'a> Alu<'a> {
    pub(crate) fn bc(
        self,
        kind: u32,
        signed: bool,
        block: Def<'a>,
        x: Def<'a>,
        y: Def<'a>,
    ) -> Def<'a> {
        // SAFETY: The sampler lends the builder and all three operands from
        // this shader. Texture coordinates were reduced to the current block.
        let result = unsafe {
            pectin_graphics_air::compiler::block_texel(
                self.nir,
                kind,
                signed,
                block.0.as_ptr(),
                x.0.as_ptr(),
                y.0.as_ptr(),
            )
        };
        Def(
            NonNull::new(result).expect("Mesa returned null for bc"),
            PhantomData,
        )
    }
}

const _: () = {
    assert!(size_of::<Option<Def>>() == 8 && size_of::<Option<Pred>>() == 8);
    assert!(size_of::<Option<&Format>>() == 8);
    assert!(size_of::<Ops>() == 776 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, param) == 728);
    assert!(offset_of!(Ops, constant_zero) == 736);
    assert!(offset_of!(Ops, load) == 744);
    assert!(offset_of!(Ops, store) == 752);
    assert!(offset_of!(Ops, push_if) == 760);
    assert!(offset_of!(Ops, pop_if) == 768);
    assert!(size_of::<Builder>() == 64 && align_of::<Builder>() == 8);
    assert!(size_of::<Alu>() == 16 && align_of::<Alu>() == 8);
    assert!(offset_of!(Alu, nir) == 0);
    assert!(offset_of!(Alu, ops) == 8);
    assert!(offset_of!(Builder, alu) == 0);
    assert!(offset_of!(Builder, lower) == 16);
    assert!(offset_of!(Builder, format) == 24);
    assert!(offset_of!(Builder, slot) == 32);
    assert!(offset_of!(Builder, size_offset) == 36);
    assert!(offset_of!(Builder, swizzle) == 40);
    assert!(offset_of!(Builder, mip_slot_base) == 44);
    assert!(offset_of!(Builder, render) == 48);
    assert!(offset_of!(Builder, mip_used) == 56);
    assert!(size_of::<Option<&Cell<u32>>>() == 8);
    assert!(size_of::<Sample>() == 136 && align_of::<Sample>() == 8);
    assert!(offset_of!(Sample, builder) == 0);
    assert!(offset_of!(Sample, coord) == 64);
    assert!(offset_of!(Sample, offset) == 72);
    assert!(offset_of!(Sample, comparison) == 80);
    assert!(offset_of!(Sample, lod) == 88);
    assert!(offset_of!(Sample, bias) == 96);
    assert!(offset_of!(Sample, minimum) == 104);
    assert!(offset_of!(Sample, sampler) == 112);
    assert!(offset_of!(Sample, dimension) == 128);
    assert!(offset_of!(Sample, array_channel) == 129);
    assert!(offset_of!(Sample, component) == 130);
    assert!(offset_of!(Sample, offset_channels) == 131);
    assert!(offset_of!(Sample, explicit_lod) == 132);
    assert!(offset_of!(Sample, implicit_lod) == 133);
    assert!(offset_of!(Sample, gather) == 134);
    assert!(offset_of!(Sample, query) == 135);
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

impl<'a> Alu<'a> {
    pub(crate) fn parameter(self, offset: u32, words: u32) -> Def<'a> {
        assert!((1..=4).contains(&words));
        // SAFETY: This is the borrowed shader's parameter block. The width is
        // checked above, and the offset becomes a shader constant.
        unsafe { (self.ops.param)(self.nir, offset, words) }.expect("Mesa returned null for param")
    }
}

impl<'a> Builder<'a> {
    pub(crate) fn bound_format(self) -> Option<&'a Format> {
        self.format
    }

    pub(crate) fn format(self) -> &'a Format {
        self.format.expect("only texture queries can lack a format")
    }

    pub(crate) fn slot(self) -> u32 {
        self.slot
    }

    pub(crate) fn size_offset(self) -> u32 {
        self.size_offset
    }

    pub(crate) fn is_zero(self, value: Def<'a>) -> bool {
        // SAFETY: The definition and its parent instruction remain live.
        unsafe { (self.ops.constant_zero)(value) }
    }

    pub(crate) fn render_mip_offset(self) -> Option<u32> {
        if !self.render {
            return None;
        }
        params::render_mip_offset(self.mip_slot_base, self.slot, self.mip_used?)
    }

    pub(crate) fn load(self, address: Def<'a>, words: u32) -> Def<'a> {
        assert!(matches!(words, 1 | 2 | 4));
        // SAFETY: The lower context and slot belong to this builder. Mesa
        // receives a supported width and its matching power-of-two alignment.
        unsafe { (self.ops.load)(self.nir, self.lower, words, self.slot, address, words * 4) }
            .expect("Mesa returned null for load")
    }

    pub(crate) fn store(self, index: Def<'a>, address: Def<'a>, value: Def<'a>, bytes: u32) {
        // SAFETY: The adapter checks the width and component count before
        // narrowing a word or emitting the SSBO store in this shader.
        unsafe { (self.ops.store)(self.nir, index, address, value, bytes) }
    }

    pub(crate) fn when(self, condition: Pred<'a>, body: impl FnOnce()) {
        // SAFETY: The condition is a one-bit predicate in this shader. The
        // only safe interface for nesting another branch also closes it.
        let branch = unsafe { (self.ops.push_if)(self.nir, condition) };
        assert!(!branch.is_null());
        body();
        // SAFETY: Close the matching branch on the same builder.
        unsafe { (self.ops.pop_if)(self.nir, branch) }
    }
}

/// Build one raw-memory texture sample, gather or LOD query.
///
/// # Safety
/// `lower_sample` must provide a fully initialized, immutable request with a
/// live builder, its matching operations table and lower context, and exclusive
/// access to the shader during this call. A non-null mip mask must be a
/// live, initialized, exclusively lent u32. All present definitions
/// must belong to that shader and match the texture operation's operand sizes.
/// The format must come from the format table, or be absent for a query.
/// Callbacks must not unwind. Each non-null result must be a live definition
/// in this shader. An unexpected null result aborts the host process.
// SAFETY: This is the unique export declared by mfcs_sample.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn pectin_sample_lower<'a>(sample: &Sample<'a>) -> Def<'a> {
    sample.lower()
}

/// # Safety
/// Supply the live, exclusive builder and callbacks from `sample_builder`
/// under the same conditions as `pectin_sample_lower`. Any LOD must be a
/// scalar integer in the same shader.
// SAFETY: Sole implementation of pectin_texel_mip in mfcs_sample.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texel_mip<'a>(b: Builder<'a>, lod: Option<Def<'a>>) -> Def<'a> {
    b.mip(lod)
}

/// # Safety
/// Supply the exclusive builder and callbacks described by `pectin_sample_lower`.
/// Level queries need no format.
// SAFETY: Sole implementation of pectin_texel_levels in mfcs_sample.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texel_levels(b: Builder<'_>) -> Def<'_> {
    b.levels()
}

/// # Safety
/// Supply the builder and optional level described by `pectin_texel_mip`.
/// The component count and dimensions must describe a texture size query.
// SAFETY: Sole implementation of pectin_texel_size in mfcs_sample.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texel_size<'a>(
    b: Builder<'a>,
    lod: Option<Def<'a>>,
    dimension: u8,
    array: bool,
    count: u8,
) -> Def<'a> {
    b.dimensions(lod, dimension, array, count)
}

/// # Safety
/// Supply the builder and optional level described by `pectin_texel_mip`, a
/// bound memory format and a live integer coordinate with the indicated axes.
// SAFETY: Sole implementation of pectin_texel_read in mfcs_sample.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texel_read<'a>(
    b: Builder<'a>,
    coord: Def<'a>,
    lod: Option<Def<'a>>,
    dimension: u8,
    array: bool,
) -> Def<'a> {
    b.read(coord, lod, dimension, array)
}

/// # Safety
/// Supply the builder and format described by `pectin_texel_read`, two live
/// integer coordinates and an optional scalar sample index in that shader.
// SAFETY: Sole implementation of pectin_texel_read_ms in mfcs_sample.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texel_read_ms<'a>(
    b: Builder<'a>,
    coord: Def<'a>,
    sample: Option<Def<'a>>,
) -> Def<'a> {
    b.read_ms(coord, sample)
}

/// # Safety
/// Supply the builder and format described by `pectin_texel_read` and a live
/// 32-bit value with the given component count in the same shader.
// SAFETY: Sole implementation of pectin_texel_swizzle in mfcs_sample.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texel_swizzle<'a>(
    b: Builder<'a>,
    value: Def<'a>,
    count: u8,
) -> Def<'a> {
    b.read_swizzle(value, count)
}

/// # Safety
/// Supply the builder, format, level and coordinate described by
/// `pectin_texel_read` and a four-component 32-bit value in a compute shader.
/// A failed native conversion can pass null and terminates the process.
// SAFETY: Sole implementation of pectin_texel_write in mfcs_sample.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texel_write<'a>(
    b: Builder<'a>,
    coord: Def<'a>,
    lod: Def<'a>,
    value: Option<Def<'a>>,
    dimension: u8,
    array: bool,
) {
    let value = value.expect("Mesa returned null converting the texel value");
    b.write(coord, lod, value, dimension, array);
}

/// # Safety
/// Supply the compute builder, format and value described by `pectin_texel_write`
/// with scalar SSBO index and byte address definitions in that shader.
/// Native builder results may be null on allocation failure.
// SAFETY: Sole implementation of pectin_texel_write_at in mfcs_sample.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_texel_write_at<'a>(
    b: Builder<'a>,
    index: Option<Def<'a>>,
    address: Option<Def<'a>>,
    value: Option<Def<'a>>,
) {
    let index = index.expect("Mesa returned null for the imageblock SSBO index");
    let address = address.expect("Mesa returned null for the imageblock address");
    let value = value.expect("Mesa returned null for the imageblock value");
    b.write_at(index, address, value);
}
