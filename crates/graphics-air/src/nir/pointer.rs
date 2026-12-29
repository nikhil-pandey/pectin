//! Translate the pointer fields of an AIR value into shader-scoped handles.

use super::{Builder, Def, Local, Pred};
use crate::air2nir::pointer::lower::{self, Address};
use crate::llvm::pointer::Pointer;
use core::ffi::{CStr, c_char};
use core::marker::PhantomData;
use core::mem::{align_of, offset_of, size_of};
use core::ptr::{null, null_mut};

#[repr(C)]
pub(super) struct RawAddress<'a> {
    pub(super) root: Pointer,
    pub(super) offset: Def<'a>,
    pub(super) nn: Pred<'a>,
    pub(super) which: Def<'a>,
}

const _: () = {
    type Raw = RawAddress<'static>;
    assert!(size_of::<Raw>() == 56 && align_of::<Raw>() == 8);
    assert!(offset_of!(Raw, root) == 0 && offset_of!(Raw, offset) == 32);
    assert!(offset_of!(Raw, nn) == 40 && offset_of!(Raw, which) == 48);
};

impl<'a> RawAddress<'a> {
    pub(super) fn decode(self) -> Address<'a> {
        Address {
            root: self.root,
            offset: (!self.offset.0.is_null()).then_some(self.offset),
            nonnull: (!self.nn.0.is_null()).then_some(self.nn),
            which: (!self.which.0.is_null()).then_some(self.which),
        }
    }

    fn encode(address: Address<'a>) -> Self {
        Self {
            root: address.root,
            offset: address.offset.unwrap_or(Def(null_mut(), PhantomData)),
            nn: address.nonnull.unwrap_or(Pred(null_mut(), PhantomData)),
            which: address.which.unwrap_or(Def(null_mut(), PhantomData)),
        }
    }
}

/// # Safety
/// Supply a live exclusive builder, two addresses from its shader and a
/// writable result slot. Memory pointers must have a scalar offset, dynamic
/// buffers a selector and nullable pointers a one-bit predicate.
// SAFETY: Sole definition of mf_air_compare_pointer in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_compare_pointer<'a>(
    b: Builder<'a>,
    pred: u32,
    x: RawAddress<'a>,
    y: RawAddress<'a>,
    out: *mut Pred<'a>,
) -> *const c_char {
    match lower::compare(b, pred, x.decode(), y.decode()) {
        Ok(result) => {
            // SAFETY: The caller supplies a writable nir_def * slot.
            unsafe { out.write(result) };
            null()
        }
        Err(error) => error.as_ptr(),
    }
}

/// # Safety
/// Supply the same address and builder invariants as mf_air_compare_pointer,
/// a one-bit condition from that shader and a writable mf_air_address slot.
// SAFETY: Sole definition of mf_air_select_pointer in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_select_pointer<'a>(
    b: Builder<'a>,
    cond: Pred<'a>,
    x: RawAddress<'a>,
    y: RawAddress<'a>,
    out: *mut RawAddress<'a>,
) -> bool {
    let Some(result) = lower::select(b, cond, x.decode(), y.decode()) else {
        return false;
    };
    // SAFETY: The caller supplies a writable slot with the checked layout.
    unsafe { out.write(RawAddress::encode(result)) };
    true
}

// air2nir.c resolves the incoming address after positioning the builder at
// the predecessor. Emit its stores before another edge can move that cursor.
#[repr(C)]
pub(crate) struct PointerStore<'a> {
    root: Pointer,
    incoming: RawAddress<'a>,
    offset: Local<'a>,
    which: Local<'a>,
    nn: Local<'a>,
}

const _: () = {
    type Raw = PointerStore<'static>;
    assert!(size_of::<Raw>() == 112 && align_of::<Raw>() == 8);
    assert!(offset_of!(Raw, root) == 0 && offset_of!(Raw, incoming) == 32);
    assert!(offset_of!(Raw, offset) == 88 && offset_of!(Raw, which) == 96);
    assert!(offset_of!(Raw, nn) == 104);
};

impl<'a> PointerStore<'a> {
    pub(crate) fn emit(self, b: Builder<'a>) -> Result<(), &'static CStr> {
        lower::store_phi(
            b,
            self.root,
            self.incoming.decode(),
            self.offset,
            self.which.optional(),
            self.nn.optional(),
        )
    }
}

/// # Safety
/// Supply the same address and builder invariants as mf_air_compare_pointer.
/// The offset and any non-null selector and predicate variables must be the
/// destination phi's scalar temporaries in this function.
// SAFETY: Sole definition of mf_air_store_pointer_phi in air_lower.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_store_pointer_phi<'a>(
    b: Builder<'a>,
    root: Pointer,
    incoming: RawAddress<'a>,
    offset: Local<'a>,
    which: Local<'a>,
    nn: Local<'a>,
) -> *const c_char {
    let store = PointerStore {
        root,
        incoming,
        offset,
        which,
        nn,
    };
    match store.emit(b) {
        Ok(()) => null(),
        Err(error) => error.as_ptr(),
    }
}
