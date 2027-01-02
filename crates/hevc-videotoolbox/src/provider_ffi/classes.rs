//! Class records from the pinned WebKit CMBaseObjectSPI.h and VTVideoDecoderSPI.h.
//! See media/hevc/spi/WEBKIT.rev and third_party/licenses/webkit.txt (Apple Inc., 2020).
//! The provider aligns all three static records to eight bytes. The packed SPI
//! declarations have the same offsets on our 64-bit targets. Unused words stay zero.

use super::{Context, Object, Provider};
use core::mem::{offset_of, size_of};

#[repr(C, align(8))]
struct Base {
    version: u64,
    storage: usize,
    equal: usize,
    invalidate: unsafe extern "C" fn(Context) -> i32,
    finalize: unsafe extern "C" fn(Context),
    description: usize,
    copy_property: unsafe extern "C" fn(Context, Object, Object, *mut Object) -> i32,
    set_property: usize,
    barrier: usize,
    protocols: usize,
}

#[repr(C, align(8))]
struct Decoder {
    version: u64,
    start_session: unsafe extern "C" fn(Context, Context, Object) -> i32,
    decode: unsafe extern "C" fn(Context, Context, Object, u32, *mut u32) -> i32,
    copy_supported: unsafe extern "C" fn(Context, *mut Object) -> i32,
    set_properties: usize,
    copy_serializable: usize,
    accepts: unsafe extern "C" fn(Context, Object) -> u8,
    finish: unsafe extern "C" fn(Context) -> i32,
    reserved: [usize; 3],
}

#[repr(C, align(8))]
pub(super) struct Table {
    reserved: usize,
    base: &'static Base,
    decoder: &'static Decoder,
}

pub(super) static TABLE: Table = Table {
    reserved: 0,
    base: &Base {
        version: 1,
        storage: size_of::<Provider>(),
        equal: 0,
        invalidate: super::mhp_invalidate,
        finalize: super::mhp_finalize,
        description: 0,
        copy_property: super::mhp_copy_property,
        set_property: 0,
        barrier: 0,
        protocols: 0,
    },
    decoder: &Decoder {
        // VideoToolbox asks canAcceptFormatDescription starting at version 2.
        version: 2,
        start_session: super::mhp_start_session,
        decode: super::mhp_decode,
        copy_supported: super::mhp_copy_supported,
        set_properties: 0,
        copy_serializable: 0,
        accepts: super::mhp_accepts,
        finish: super::mhp_finish,
        reserved: [0; 3],
    },
};

const _: () = {
    assert!(size_of::<Table>() == 24);
    assert!(offset_of!(Table, base) == 8 && offset_of!(Table, decoder) == 16);
    assert!(size_of::<Base>() == 80 && offset_of!(Base, storage) == 8);
    assert!(offset_of!(Base, invalidate) == 24 && offset_of!(Base, finalize) == 32);
    assert!(offset_of!(Base, copy_property) == 48);
    assert!(size_of::<Decoder>() == 88 && offset_of!(Decoder, start_session) == 8);
    assert!(offset_of!(Decoder, decode) == 16 && offset_of!(Decoder, copy_supported) == 24);
    assert!(offset_of!(Decoder, accepts) == 48 && offset_of!(Decoder, finish) == 56);
};
