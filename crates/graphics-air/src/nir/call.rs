//! Borrow the translator's memory operands and tile state for arithmetic.

use super::{
    Builder,
    memory_call::{Call, Lookup},
    simd::{SameBlock, State, Tile},
};
use crate::air2nir::call::{self, Effects, Error, Output};
use crate::llvm::Value;
use core::ffi::{c_char, c_void};
use core::mem::{offset_of, size_of};
use core::ptr::{null, null_mut};

#[repr(C)]
struct ResultSlot {
    value: *mut c_void,
    error: *const c_char,
    reverse_bits: u32,
    has_subgroups: bool,
    demote: bool,
    normalized: [u8; 96],
    writes_addresses: bool,
    store_error: *const c_char,
}

const _: () = {
    assert!(size_of::<ResultSlot>() == 128 && align_of::<ResultSlot>() == 8);
    assert!(offset_of!(ResultSlot, error) == 8 && offset_of!(ResultSlot, reverse_bits) == 16);
    assert!(offset_of!(ResultSlot, has_subgroups) == 20 && offset_of!(ResultSlot, demote) == 21);
    assert!(offset_of!(ResultSlot, normalized) == 22);
    assert!(offset_of!(ResultSlot, writes_addresses) == 118);
    assert!(offset_of!(ResultSlot, store_error) == 120);
};

/// # Safety
/// Supply a live immutable LLVM call with its argument count, an exclusive
/// builder, and a synchronous memory lookup bound to that shader.
/// All resolved definitions must be live and owned by that shader. Operand
/// and result shapes must match the intrinsic signature, including equal
/// vector widths for remainder. A non-null tile must be fully initialized.
/// Lookup follows mf_air_memory_call. Returned addresses, including any
/// private arrays, must remain live until this call returns. Callbacks must
/// not access the exclusive tile state. The block map belongs to this shader.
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
        writes_addresses: false,
        store_error: null(),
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
        returns_void: false,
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
        store: Ok(false),
    };
    let result = call::emit(b, &mut call, opencl, tile, &mut effects);
    match result {
        Ok(Output::Value(d)) => out.value = d.0,
        Ok(Output::Demote) => out.demote = true,
        Ok(Output::Barrier) | Err(Error::Lookup) => {}
        Err(Error::Message(error)) => out.error = error.as_ptr(),
        Err(Error::ReverseBits(bits)) => out.reverse_bits = bits,
    }
    out.has_subgroups = effects.has_subgroups;
    out.normalized = effects.normalized;
    match effects.store {
        Ok(written) => out.writes_addresses = written,
        Err(error) => out.store_error = error.as_ptr(),
    }
    out
}
