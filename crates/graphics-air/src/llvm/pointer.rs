//! Synchronous access to the AIR translator's value cache and visited set.

use super::{Handle, Value};
#[cfg(feature = "pointer-test")]
use crate::air2nir::pointer;
use core::mem::{align_of, offset_of, size_of};

// NIR private arrays are distinguished only by their shader-owned identity.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
#[repr(transparent)]
pub(crate) struct PrivateVariable(Handle);

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Pointer {
    pub kind: u32,
    pub resource: u32,
    pub private: PrivateVariable,
    pub candidates: u64,
    pub nullable: bool,
}

const _: () = {
    assert!(size_of::<Pointer>() == 32 && align_of::<Pointer>() == 8);
    assert!(offset_of!(Pointer, kind) == 0 && offset_of!(Pointer, resource) == 4);
    assert!(offset_of!(Pointer, private) == 8 && offset_of!(Pointer, candidates) == 16);
    assert!(offset_of!(Pointer, nullable) == 24);
};

type Lookup<'m> = unsafe extern "C" fn(Handle, Value<'m>, bool, *mut Pointer) -> bool;
type Seen<'m> = unsafe extern "C" fn(Handle, Value<'m>, bool) -> bool;

// The native translation owns both the long-lived value cache and each
// short-lived Mesa table. A query may resolve symbols in the former.
#[repr(C)]
pub(crate) struct Cache<'m> {
    data: Handle,
    lookup: Lookup<'m>,
    seen: Seen<'m>,
    table: unsafe extern "C" fn(Handle, bool),
}

const _: () = {
    type Raw = Cache<'static>;
    assert!(size_of::<Raw>() == 32 && align_of::<Raw>() == 8);
    assert!(offset_of!(Raw, data) == 0 && offset_of!(Raw, lookup) == 8);
    assert!(offset_of!(Raw, seen) == 16 && offset_of!(Raw, table) == 24);
};

impl<'m> Cache<'m> {
    pub(crate) fn query<T>(
        &mut self,
        value: Value<'m>,
        inspect: fn(&mut Walk<'m>, Value<'m>) -> T,
    ) -> T {
        let mut walk = Walk {
            data: self.data,
            lookup: self.lookup,
            seen: self.seen,
        };
        // SAFETY: mf_air_emit_blocks lends the cache exclusively. The
        // callbacks access a fresh table only inside this synchronous walk.
        unsafe { (self.table)(self.data, true) };
        let result = inspect(&mut walk, value);
        // SAFETY: No walk borrow escapes inspect, including on rejection.
        unsafe { (self.table)(self.data, false) };
        result
    }
}

pub(crate) struct Walk<'m> {
    data: Handle,
    lookup: Lookup<'m>,
    seen: Seen<'m>,
}

impl<'m> Walk<'m> {
    pub(crate) fn lookup(&mut self, value: Value<'m>, resolve: bool) -> Option<Pointer> {
        if !value.present() {
            return None;
        }
        let mut pointer = Pointer::default();
        // SAFETY: The caller supplies a synchronous lookup for live LLVM
        // values. It has exclusive access to the output only for this call.
        unsafe { (self.lookup)(self.data, value, resolve, &mut pointer) }.then_some(pointer)
    }

    pub(crate) fn seen(&mut self, value: Value<'m>, record: bool) -> bool {
        // SAFETY: The visited set belongs to the current walk. It stores
        // only identities of live values and cannot outlive the module.
        value.present() && unsafe { (self.seen)(self.data, value, record) }
    }
}

/// # Safety
/// The pointer value and every reachable operand must stay live and immutable.
/// Supply a fresh walk and matching synchronous callbacks as in air_analysis.h.
/// They must accept live values, leave LLVM unmodified and retain no output
/// addresses. A resolving lookup may update the native translator. For a root
/// or candidate query, out must be a separate writable mf_air_pointer slot.
// SAFETY: Sole definition of mf_air_query_pointer declared in air_analysis.h.
#[cfg(feature = "pointer-test")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_query_pointer<'m>(
    value: Value<'m>,
    query: u32,
    data: Handle,
    lookup: Lookup<'m>,
    seen: Seen<'m>,
    out: *mut Pointer,
) -> bool {
    let mut walk = Walk { data, lookup, seen };
    let result = match query {
        0 => return pointer::all_null(&mut walk, value),
        1 => pointer::root(&mut walk, value),
        2 => pointer::candidates(&mut walk, value),
        3 => return pointer::may_be_null(&mut walk, value),
        _ => return false,
    };
    let Some(pointer) = result else {
        return false;
    };
    // SAFETY: The caller supplies a writable slot for these two queries.
    unsafe { out.write(pointer) };
    true
}
