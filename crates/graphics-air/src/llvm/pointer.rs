//! Synchronous access to the AIR translator's value cache and visited set.

use super::{Handle, Value, graph::Table};
use crate::nir::values::Values;

// NIR private arrays are distinguished only by their shader-owned identity.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
#[repr(transparent)]
pub(crate) struct PrivateVariable(Handle);

impl PrivateVariable {
    pub(crate) fn as_ptr(self) -> Handle {
        self.0
    }

    pub(crate) fn from_local(local: crate::nir::Local<'_>) -> Self {
        Self(local.as_ptr())
    }
}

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
pub(crate) struct Pointer {
    pub kind: u32,
    pub resource: u32,
    pub private: PrivateVariable,
    pub candidates: u64,
    pub nullable: bool,
}

impl<'m> Values<'m> {
    pub(crate) fn query<'w, T>(
        &'w mut self,
        value: Value<'m>,
        inspect: fn(&mut Resolver<'w, 'm>, Value<'m>) -> T,
    ) -> T {
        // SAFETY: Each query has its own table, even after a rejected walk.
        let table = unsafe { Table::new(None) };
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
