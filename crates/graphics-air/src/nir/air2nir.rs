//! Mesa builders used by the AIR translator.

use super::{Builder, Def, Pred, math::int_width};
use core::ffi::c_void;

fn float_width(bits: u32) -> bool {
    matches!(bits, 16 | 32 | 64)
}

impl<'a> Def<'a> {
    pub(crate) fn as_ptr(self) -> *mut c_void {
        self.0
    }

    pub(crate) fn predicate(self) -> Pred<'a> {
        assert_eq!(self.bits(), 1);
        Pred(self.0, self.1)
    }
}

impl<'a> Pred<'a> {
    pub(crate) fn def(self) -> Def<'a> {
        Def(self.0, self.1)
    }
}

inline! {
    imm_float_n => imm_floatN_t(value: f64, bits: u32) -> Def where assert!(float_width(bits));
    imm_zero(width: u32, bits: u32) -> Def where assert!(matches!(width, 1..=5 | 8 | 16) && int_width(bits));
    b2f => b2fN(x: Pred<'a>, bits: u32) -> Def where assert!(float_width(bits));
    f2f => f2fN(x: Def<'a>, bits: u32) -> Def where assert!(x.float_width() && float_width(bits));
    f2i => f2iN(x: Def<'a>, bits: u32) -> Def where assert!(x.float_width() && matches!(bits, 8 | 16 | 32 | 64));
    f2u => f2uN(x: Def<'a>, bits: u32) -> Def where assert!(x.float_width() && matches!(bits, 8 | 16 | 32 | 64));
    i2f => i2fN(x: Def<'a>, bits: u32) -> Def where assert!(float_width(bits));
    u2f => u2fN(x: Def<'a>, bits: u32) -> Def where assert!(float_width(bits));
    ball(x: Pred<'a>) -> Pred;
    bany(x: Pred<'a>) -> Pred;
    ddx(x: Def<'a>) -> Def;
    ddy(x: Def<'a>) -> Def;
    fdot(x: Def<'a>, y: Def<'a>) -> Def where assert!(x.components() == y.components());
    imm_true() -> Pred;
    u2u64(x: Def<'a>) -> Def;
}

builders! {
    "nir_";
    atan(x: Def<'a>) -> Def if x.float_width();
    atan2(y: Def<'a>, x: Def<'a>) -> Def if x.float_width() && x.bits() == y.bits();
    format_linear_to_srgb(x: Def<'a>) -> Def;
    format_srgb_to_linear(x: Def<'a>) -> Def;
}

alu! { nir_build_alu1,
    bit_count(x: Def<'a>) -> Def;
    bitfield_reverse(x: Def<'a>) -> Def;
    fcos(x: Def<'a>) -> Def;
    ffract(x: Def<'a>) -> Def;
    find_lsb(x: Def<'a>) -> Def;
    frsq(x: Def<'a>) -> Def;
    fsat(x: Def<'a>) -> Def;
    ftrunc(x: Def<'a>) -> Def;
    uclz(x: Def<'a>) -> Def;
    unpack_64_2x32_split_x(x: Def<'a>) -> Def where assert!(x.bits() == 64);
    unpack_64_2x32_split_y(x: Def<'a>) -> Def where assert!(x.bits() == 64);
    pack_snorm_2x16(x: Def<'a>) -> Def where assert!(x.components() == 2);
    pack_snorm_4x8(x: Def<'a>) -> Def where assert!(x.components() == 4);
    pack_unorm_2x16(x: Def<'a>) -> Def where assert!(x.components() == 2);
    pack_unorm_4x8(x: Def<'a>) -> Def where assert!(x.components() == 4);
    unpack_snorm_2x16(x: Def<'a>) -> Def;
    unpack_snorm_4x8(x: Def<'a>) -> Def;
    unpack_unorm_2x16(x: Def<'a>) -> Def;
    unpack_unorm_4x8(x: Def<'a>) -> Def;
}

alu! { nir_build_alu2,
    fpow(x: Def<'a>, y: Def<'a>) -> Def;
    ine(x: Def<'a>, y: Def<'a>) -> Pred;
    ldexp(x: Def<'a>, y: Def<'a>) -> Def;
    sge(x: Def<'a>, y: Def<'a>) -> Def;
}

alu! { nir_build_alu3,
    ubitfield_extract(x: Def<'a>, offset: Def<'a>, bits: Def<'a>) -> Def;
}

const RGB565: [u32; 3] = [5, 6, 5];
const RGB10A2: [u32; 4] = [10, 10, 10, 2];

// SAFETY: Mesa's nir_format_convert.h reads one width per component.
// The unpack operation is inline and its address comes from air_math_abi.c.
unsafe extern "C" {
    fn nir_format_float_to_unorm<'a>(b: Builder<'a>, f: Def<'a>, bits: *const u32) -> Def<'a>;
    fn nir_format_unorm_to_float<'a>(b: Builder<'a>, u: Def<'a>, bits: *const u32) -> Def<'a>;
    fn nir_format_pack_uint<'a>(
        b: Builder<'a>,
        color: Def<'a>,
        bits: *const u32,
        n: u32,
    ) -> Def<'a>;
    safe static pectin_air_inline_format_unpack_uint:
        for<'a> unsafe extern "C" fn(Builder<'a>, Def<'a>, *const u32, u32) -> Def<'a>;
}

impl<'a> Builder<'a> {
    pub(crate) fn rgb(self, x: Def<'a>) -> Def<'a> {
        self.trim_vector(x, 3)
    }

    pub(crate) fn rgb565_unorm(self, x: Def<'a>) -> Def<'a> {
        assert_eq!(x.components(), 3);
        // SAFETY: The three-channel definition matches the static widths.
        let value = unsafe { nir_format_float_to_unorm(self, x, RGB565.as_ptr()) };
        assert!(!value.0.is_null());
        value
    }

    pub(crate) fn rgb565_pack(self, x: Def<'a>) -> Def<'a> {
        assert_eq!(x.components(), 3);
        // SAFETY: Both inputs provide the requested three components.
        let value = unsafe { nir_format_pack_uint(self, x, RGB565.as_ptr(), 3) };
        assert!(!value.0.is_null());
        value
    }

    pub(crate) fn rgb10a2_unorm(self, x: Def<'a>) -> Def<'a> {
        assert_eq!(x.components(), 4);
        // SAFETY: The four-channel definition matches the static widths.
        let value = unsafe { nir_format_float_to_unorm(self, x, RGB10A2.as_ptr()) };
        assert!(!value.0.is_null());
        value
    }

    pub(crate) fn rgb10a2_float(self, x: Def<'a>) -> Def<'a> {
        assert_eq!(x.components(), 4);
        // SAFETY: The four-channel definition matches the static widths.
        let value = unsafe { nir_format_unorm_to_float(self, x, RGB10A2.as_ptr()) };
        assert!(!value.0.is_null());
        value
    }

    pub(crate) fn rgb10a2_pack(self, x: Def<'a>) -> Def<'a> {
        assert_eq!(x.components(), 4);
        // SAFETY: Both inputs provide the requested four components.
        let value = unsafe { nir_format_pack_uint(self, x, RGB10A2.as_ptr(), 4) };
        assert!(!value.0.is_null());
        value
    }

    pub(crate) fn rgb10a2_unpack(self, x: Def<'a>) -> Def<'a> {
        // SAFETY: The shader owns the packed value and the static array
        // supplies exactly the four requested output widths.
        let value = unsafe { pectin_air_inline_format_unpack_uint(self, x, RGB10A2.as_ptr(), 4) };
        assert!(!value.0.is_null());
        value
    }
}
