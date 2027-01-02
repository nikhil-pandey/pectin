//! Synchronous access to the AIR translator's value cache and visited set.

use super::{Handle, Value};
use crate::nir::values::Values;
use core::mem::{align_of, offset_of, size_of};

// NIR private arrays are distinguished only by their shader-owned identity.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
#[repr(transparent)]
pub(crate) struct PrivateVariable(Handle);

#[cfg(native_lower_test)]
impl PrivateVariable {
    // The lowering fixture compares identities only. No memory access uses these slots.
    pub(crate) fn identity(slot: &'static i32) -> Self {
        Self(core::ptr::from_ref(slot).cast_mut().cast())
    }
}

#[cfg(native_reflection_test)]
impl PrivateVariable {
    // As in the standalone pointer walk, use the immutable LLVM value as
    // an identity only. No query ever follows this handle as a Mesa variable.
    pub(super) fn fixture(value: Value<'_>) -> Self {
        Self(value.0)
    }
}

#[derive(Clone, Copy, Default)]
#[cfg_attr(native_reflection_test, derive(PartialEq, Eq))]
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

// SAFETY: These air_entry_abi.c adapters create, access and destroy a Mesa
// pointer table. It records identities only, never dereferencing keys.
unsafe extern "C" {
    fn pectin_air_pointer_table(ctx: Handle) -> Handle;
    fn pectin_air_pointer_seen(data: Handle, value: Handle, record: bool) -> bool;
    fn pectin_air_free_pointer_table(data: Handle);
}

pub(super) struct Table(Handle);

impl Table {
    /// # Safety
    /// Supply null for an independent table or a live translation context
    /// whose allocation arena outlives the table.
    pub(super) unsafe fn new(ctx: Handle) -> Self {
        // SAFETY: The caller guarantees the optional arena lifetime.
        Self(unsafe { pectin_air_pointer_table(ctx) })
    }

    pub(super) fn seen(&mut self, key: Handle, record: bool) -> bool {
        // SAFETY: The table is private to this walk and only compares keys.
        unsafe { pectin_air_pointer_seen(self.0, key, record) }
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        // SAFETY: The table belongs to this walk and has no other owners.
        unsafe { pectin_air_free_pointer_table(self.0) };
    }
}

impl<'m> Values<'m> {
    pub(crate) fn query<'w, T>(
        &'w mut self,
        value: Value<'m>,
        inspect: fn(&mut Resolver<'w, 'm>, Value<'m>) -> T,
    ) -> T {
        // SAFETY: Each query has its own table, even after a rejected walk.
        let table = unsafe { Table::new(core::ptr::null_mut()) };
        inspect(
            &mut Resolver {
                table,
                values: self,
            },
            value,
        )
    }
}

// Keep the standalone pointer fixture independent of Mesa and the value
// cache. The production walk resolves operands directly in its translator.
pub(crate) trait Walk<'m> {
    fn lookup(&mut self, value: Value<'m>, resolve: bool) -> Option<Pointer>;
    fn seen(&mut self, value: Value<'m>, record: bool) -> bool;
}

pub(crate) struct Resolver<'w, 'm> {
    table: Table,
    values: &'w mut Values<'m>,
}

impl<'m> Walk<'m> for Resolver<'_, 'm> {
    fn lookup(&mut self, value: Value<'m>, resolve: bool) -> Option<Pointer> {
        if !value.present() {
            return None;
        }
        let entry = if resolve {
            self.values.get(value)
        } else {
            self.values.cached(value)
        }?;
        Some(self.values.address(entry).root)
    }

    fn seen(&mut self, value: Value<'m>, record: bool) -> bool {
        value.present() && self.table.seen(value.0, record)
    }
}
