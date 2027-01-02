//! Imageblock metadata and Mesa stores for the AIR translator.
//! Mesa 26.3.2 src/compiler/nir/nir_builder_opcodes_h.py, © 2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{
    Builder, Def,
    texture::{Dim, Texel},
};
use crate::air2nir::imageblock::Pixel;
use core::ffi::c_void;
use core::mem::offset_of;

/// Mesa subpass formats shared with compute imageblock lowering. Index by
/// floating point, 32-bit components, and channel count minus one.
pub const SLICE_FORMATS: [[[u32; 4]; 2]; 2] = [
    [[45, 46, 47, 48], [13, 14, 15, 16]],
    [[53, 54, 55, 56], [21, 22, 23, 24]],
];

inline! {
    workgroup_id => load_workgroup_id() -> Def;
    workgroup_size => load_workgroup_size() -> Def;
    trim_vector(x: Def<'a>, width: u32) -> Def where assert!(matches!(width, 1..=4) && width <= x.components());
}

#[derive(Default)]
#[repr(C)]
pub(super) struct ImageIndices {
    pub(super) _reserved: i32,
    pub(super) dimension: u32,
    pub(super) array: bool,
    pub(super) format: u32,
    pub(super) access: u32,
    pub(super) range_base: u32,
    pub(super) source_type: u8,
}

const _: () = {
    assert!(size_of::<ImageIndices>() == 28 && align_of::<ImageIndices>() == 4);
    assert!(offset_of!(ImageIndices, _reserved) == 0 && offset_of!(ImageIndices, dimension) == 4);
    assert!(offset_of!(ImageIndices, array) == 8 && offset_of!(ImageIndices, format) == 12);
    assert!(offset_of!(ImageIndices, access) == 16 && offset_of!(ImageIndices, range_base) == 20);
    assert!(offset_of!(ImageIndices, source_type) == 24);
};

// SAFETY: air_math_abi.c checks the indices and exposes Mesa's generated
// inline function. It copies five definitions into one new intrinsic.
unsafe extern "C" {
    pub(super) safe static pectin_air_image_store: for<'a> unsafe extern "C" fn(
        Builder<'a>,
        Def<'a>,
        Def<'a>,
        Def<'a>,
        Def<'a>,
        Def<'a>,
        ImageIndices,
    ) -> *mut c_void;
}

/// Emit one compiler store without recording AIR translation metadata.
///
/// # Safety
/// Supply the live builder and five matching operands from its shader. The
/// dimension, format, access mask and source type must be Mesa image tags.
pub unsafe fn image_store(
    builder: *mut c_void,
    sources: [*mut c_void; 5],
    dimension: u32,
    array: bool,
    format: u32,
    source_type: u8,
    coherent: bool,
) -> *mut c_void {
    let indices = ImageIndices {
        _reserved: 0,
        dimension,
        array,
        format,
        access: u32::from(coherent),
        range_base: 0,
        source_type,
    };
    let b = Builder(builder, core::marker::PhantomData);
    let [image, coord, sample, data, lod] = sources.map(|p| Def(p, core::marker::PhantomData));
    // SAFETY: The caller supplies operands belonging to this shader. Mesa
    // retains all sources and returns the newly linked store instruction.
    unsafe { pectin_air_image_store(b, image, coord, sample, data, lod, indices) }
}

impl<'a> Def<'a> {
    pub(crate) fn same(self, other: Self) -> bool {
        self.0 == other.0
    }
}

impl<'a> Builder<'a> {
    pub(super) fn store_image(
        self,
        slot: u32,
        dimension: u32,
        array: bool,
        format: u32,
        texel: Texel,
        [image, coord, sample, data, lod]: [Def<'a>; 5],
    ) {
        let indices = ImageIndices {
            _reserved: 0,
            dimension,
            array,
            format,
            access: 0,
            range_base: 0,
            source_type: texel as u8,
        };
        // SAFETY: All operands borrow this shader. Each caller selects a
        // validated texture format or subpass and passes the matching shape.
        unsafe { pectin_air_image_store(self, image, coord, sample, data, lod, indices) };
        self.record_image(slot);
    }

    pub(crate) fn tile_store(self, slot: u32, coord: Def<'a>, pixel: Def<'a>) {
        assert!(coord.components() == 2 && pixel.components() <= 4);
        let sources = [
            self.imm_int(slot as i32),
            self.pad_vec4(coord),
            self.imm_int(0),
            self.pad_vec4(pixel),
            self.imm_int(0),
        ];
        self.store_image(slot, Dim::D2 as u32, false, 24, Texel::Float, sources);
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
        let format = SLICE_FORMATS[pixel.float as usize][(pixel.bits == 32) as usize]
            [pixel.count as usize - 1];
        let sources = [self.imm_int(slot as i32), dst_size, member, origin, lod];
        // GLSL_SAMPLER_DIM_SUBPASS carries the deferred slice format.
        self.store_image(slot, 9, false, format, Texel::Uint, sources);
    }
}
