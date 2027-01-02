//! Imageblock metadata and Mesa stores for the AIR translator.

use super::{Builder, Def};
use crate::air2nir::imageblock::Pixel;

inline! {
    workgroup_id => load_workgroup_id() -> Def;
    workgroup_size => load_workgroup_size() -> Def;
    trim_vector(x: Def<'a>, width: u32) -> Def where assert!(matches!(width, 1..=4) && width <= x.components());
}

// SAFETY: Both wrappers in air_math_abi.c insert a single store into the
// current shader, borrowing definitions from the same builder.
unsafe extern "C" {
    fn pectin_nir_tile_store<'a>(b: Builder<'a>, slot: u32, coord: Def<'a>, pixel: Def<'a>);
    fn pectin_nir_slice_store<'a>(
        b: Builder<'a>,
        slot: u32,
        dst_size: Def<'a>,
        member: Def<'a>,
        origin: Def<'a>,
        lod: Def<'a>,
        is_float: bool,
        bits: u32,
        count: u32,
    );
}

impl<'a> Def<'a> {
    pub(crate) fn same(self, other: Self) -> bool {
        self.0 == other.0
    }
}

impl<'a> Builder<'a> {
    pub(crate) fn tile_store(self, slot: u32, coord: Def<'a>, pixel: Def<'a>) {
        assert!(coord.components() == 2 && pixel.components() <= 4);
        // SAFETY: Mesa can pad both checked definitions to four channels.
        unsafe { pectin_nir_tile_store(self, slot, coord, pixel) }
    }

    pub(crate) fn slice_store(
        self,
        slot: u32,
        dst_size: Def<'a>,
        member: Def<'a>,
        origin: Def<'a>,
        lod: Def<'a>,
        pixel: Pixel,
    ) {
        assert!(dst_size.components() == 4 && origin.components() == 4);
        assert!(matches!(pixel.bits, 16 | 32) && (1..=4).contains(&pixel.count));
        // SAFETY: The four sources belong to this shader. The scalar type
        // and checked channel count select a valid entry in the format table.
        unsafe {
            pectin_nir_slice_store(
                self,
                slot,
                dst_size,
                member,
                origin,
                lod,
                pixel.float,
                pixel.bits,
                pixel.count,
            )
        }
    }
}
