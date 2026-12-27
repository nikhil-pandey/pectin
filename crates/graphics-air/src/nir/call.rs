//! Borrow the translator's operand table, secondary-result store and tile state.

use super::{
    Builder, Def,
    simd::{SameBlock, State, Tile},
    texture::{Call, Lookup},
};
use crate::air2nir::call::{self, Effects, Error, Output};
use crate::llvm::Value;
use core::ffi::{c_char, c_void};
use core::mem::{offset_of, size_of};
use core::ptr::{null, null_mut};

type Store<'a> = unsafe extern "C" fn(*mut c_void, Value<'a>, Def<'a>);

#[repr(C)]
struct ResultSlot {
    value: *mut c_void,
    error: *const c_char,
    reverse_bits: u32,
    has_subgroups: bool,
    demote: bool,
    normalized: [u8; 96],
}

const _: () = {
    assert!(size_of::<ResultSlot>() == 120 && align_of::<ResultSlot>() == 8);
    assert!(offset_of!(ResultSlot, error) == 8 && offset_of!(ResultSlot, reverse_bits) == 16);
    assert!(offset_of!(ResultSlot, has_subgroups) == 20 && offset_of!(ResultSlot, demote) == 21);
    assert!(offset_of!(ResultSlot, normalized) == 22);
};

/// # Safety
/// Supply a live immutable LLVM call with its argument count, an exclusive
/// builder, and synchronous lookup and store callbacks bound to that shader.
/// All resolved definitions must be live and owned by that shader. Operand
/// and result shapes must match the intrinsic signature, including equal
/// vector widths for remainder. A non-null tile must be fully initialized.
/// Lookup follows mf_air_texture_lookup. Store writes through a previously
/// resolved memory operand. Neither callback may access the optional exclusive
/// tile state. The block map and its reader belong to this translation.
// SAFETY: Sole definition of mf_air_arithmetic_call in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_arithmetic_call<'a>(
    b: Builder<'a>,
    value: Value<'a>,
    count: u32,
    opencl: bool,
    int64: bool,
    data: *mut c_void,
    lookup: Lookup<'a>,
    store: Store<'a>,
    tile: *mut State,
    blocks: *mut c_void,
    same_block: SameBlock<'a>,
) -> ResultSlot {
    let mut out = ResultSlot {
        value: null_mut(),
        error: null(),
        reverse_bits: 0,
        has_subgroups: false,
        demote: false,
        normalized: [0; 96],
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
    // SAFETY: Only tile shaders supply an initialized, exclusively borrowed state.
    let tile = unsafe { tile.as_mut() }.map(|state| Tile {
        state,
        blocks,
        same_block,
    });
    let mut effects = Effects {
        has_subgroups: false,
        normalized: [0; 96],
    };
    let result = call::emit(b, &mut call, opencl, tile, &mut effects, |dest, value| {
        // SAFETY: The destination was resolved as memory in this module and
        // the second result is a live definition owned by the same shader.
        unsafe { store(data, dest, value) };
    });
    match result {
        Ok(Output::Value(d)) => out.value = d.0,
        Ok(Output::Demote) => out.demote = true,
        Ok(Output::Barrier) | Err(Error::Lookup) => {}
        Err(Error::Message(error)) => out.error = error.as_ptr(),
        Err(Error::ReverseBits(bits)) => out.reverse_bits = bits,
    }
    out.has_subgroups = effects.has_subgroups;
    out.normalized = effects.normalized;
    out
}
