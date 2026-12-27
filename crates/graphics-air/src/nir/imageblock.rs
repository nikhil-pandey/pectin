//! Imageblock metadata and Mesa stores for the AIR translator.

use super::{
    Builder, Def,
    texture::{Call, Lookup},
};
use crate::air2nir::imageblock::{self, Allocation, Layout, Output, Pixel, Status};
use crate::llvm::Value;
use core::ffi::c_void;
use core::mem::{offset_of, size_of};
use core::ptr::null_mut;
use core::slice;

builders! {
    "pectin_nir_math_";
    workgroup_id() -> Def;
    workgroup_size() -> Def;
    trim_vector(x: Def<'a>, width: u32) -> Def if matches!(width, 1..=4) && width <= x.components();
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

#[repr(C)]
struct Metadata<'a> {
    size: Def<'a>,
    base: Def<'a>,
    offsets: *const u32,
    targets: *const u32,
    members: u32,
    pixel_bytes: u32,
    texture_mask: u32,
}

#[repr(C)]
struct ResultSlot {
    value: *mut c_void,
    status: Status,
    detail: u32,
    slot: u32,
    min_w: u32,
    min_h: u32,
}

const _: () = {
    assert!(size_of::<Allocation>() == 8 && align_of::<Allocation>() == 4);
    assert!(offset_of!(Allocation, shared_size) == 4);
    assert!(size_of::<Metadata>() == 48 && align_of::<Metadata>() == 8);
    assert!(offset_of!(Metadata, base) == 8 && offset_of!(Metadata, offsets) == 16);
    assert!(offset_of!(Metadata, targets) == 24 && offset_of!(Metadata, members) == 32);
    assert!(offset_of!(Metadata, pixel_bytes) == 36 && offset_of!(Metadata, texture_mask) == 40);
    assert!(size_of::<ResultSlot>() == 32 && align_of::<ResultSlot>() == 8);
    assert!(offset_of!(ResultSlot, status) == 8 && offset_of!(ResultSlot, detail) == 12);
    assert!(offset_of!(ResultSlot, slot) == 16 && offset_of!(ResultSlot, min_w) == 20);
    assert!(offset_of!(ResultSlot, min_h) == 24);
};

/// # Safety
/// Supply the argument metadata from a module held live and immutable for the call.
// SAFETY: Sole definition of mf_air_has_implicit_imageblock in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_has_implicit_imageblock(arguments: Value<'_>) -> bool {
    imageblock::has_implicit_imageblock(arguments)
}

// SAFETY: Sole definition of mf_air_allocate_imageblock in air_lower.h.
#[unsafe(no_mangle)]
extern "C" fn mf_air_allocate_imageblock(
    shared_size: u32,
    min_w: u32,
    min_h: u32,
    pixel_bytes: u32,
) -> Allocation {
    imageblock::allocate(shared_size, min_w, min_h, pixel_bytes)
}

/// # Safety
/// Supply an exclusive builder and a live LLVM call and argument count.
/// The metadata describes the same shader. It has two non-null arrays of
/// at least members entries, immutable throughout the call. The optional
/// size is a two-component definition and the optional base is scalar.
/// The synchronous lookup resolves live LLVM operands to shader-owned
/// definitions as specified for mf_air_texture_lookup in air_lower.h.
// SAFETY: Sole definition of mf_air_imageblock_call in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_imageblock_call<'a>(
    b: Builder<'a>,
    value: Value<'a>,
    count: u32,
    int64: bool,
    block: &Metadata<'a>,
    data: *mut c_void,
    lookup: Lookup<'a>,
) -> ResultSlot {
    let mut out = ResultSlot {
        value: null_mut(),
        status: Status::Other,
        detail: 0,
        slot: u32::MAX,
        min_w: 0,
        min_h: 0,
    };
    let Some(inst) = value.instruction() else {
        return out;
    };
    let mut call = Call {
        data,
        lookup,
        inst,
        count,
        int64,
        fragment: false,
    };
    let members = block.members.min(8) as usize;
    let layout = Layout {
        size: (!block.size.0.is_null()).then_some(block.size),
        base: (!block.base.0.is_null()).then_some(block.base),
        // SAFETY: Only the initialized prefix of the two fixed-size arrays
        // in ctx is borrowed, within the MF_AIR_TILE_MAX_RTS bound.
        offsets: unsafe { slice::from_raw_parts(block.offsets, members) },
        // SAFETY: The corresponding render targets have the same count.
        targets: unsafe { slice::from_raw_parts(block.targets, members) },
        pixel_bytes: block.pixel_bytes,
        texture_mask: block.texture_mask,
    };
    let mut effects = imageblock::Effects::default();
    out.status = match imageblock::emit(b, &mut call, layout, &mut effects) {
        Ok(Output::Value(value)) => {
            out.value = value.0;
            Status::Value
        }
        Ok(Output::Shared(offset)) => {
            out.value = offset.0;
            Status::Shared
        }
        Ok(Output::Null) => Status::Null,
        Ok(Output::Store) => Status::Store,
        Err(status) => status,
    };
    out.detail = effects.detail;
    out.slot = effects.slot.unwrap_or(u32::MAX);
    out.min_w = effects.min_w;
    out.min_h = effects.min_h;
    out
}
