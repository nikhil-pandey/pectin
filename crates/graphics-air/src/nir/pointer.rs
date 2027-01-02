//! Translate the pointer fields of an AIR value into shader-scoped handles.

use super::{Def, Pred};
use crate::air2nir::pointer::lower::Address;
use crate::llvm::pointer::Pointer;
use core::marker::PhantomData;
use core::mem::{align_of, offset_of, size_of};
use core::ptr::null_mut;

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

    pub(super) fn encode(address: Address<'a>) -> Self {
        Self {
            root: address.root,
            offset: address.offset.unwrap_or(Def(null_mut(), PhantomData)),
            nn: address.nonnull.unwrap_or(Pred(null_mut(), PhantomData)),
            which: address.which.unwrap_or(Def(null_mut(), PhantomData)),
        }
    }
}
