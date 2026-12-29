//! Operand resolution for memory builtins and arithmetic calls.

use super::{Def, values::Values};
#[cfg(feature = "comparison")]
use super::{memory, pointer::RawAddress};
use crate::air2nir::pointer::{builtins::Error, memory::Memory};
use crate::llvm::{Value, ir::Instruction};
#[cfg(feature = "comparison")]
use core::ffi::c_void;
#[cfg(feature = "comparison")]
use core::mem::MaybeUninit;
#[cfg(feature = "comparison")]
use core::mem::offset_of;
#[cfg(feature = "comparison")]
use core::ptr::null_mut;

// Keep scripted lookups statically separate from the translator. The
// standalone comparison fixtures link neither its cache nor its callbacks.
pub(crate) trait Lookup<'a> {
    fn pointer(&mut self, value: Value<'a>) -> Result<Option<Memory<'a>>, Error>;
    fn plain_value(&mut self, value: Value<'a>) -> Result<Option<Def<'a>>, Error>;
}

impl<'a> Lookup<'a> for &mut Values<'a> {
    fn pointer(&mut self, value: Value<'a>) -> Result<Option<Memory<'a>>, Error> {
        let memory = self.memory(value);
        (!self.failed()).then_some(memory).ok_or(Error::Lookup)
    }

    fn plain_value(&mut self, value: Value<'a>) -> Result<Option<Def<'a>>, Error> {
        let def = self.plain(value);
        (!self.failed()).then_some(def).ok_or(Error::Lookup)
    }
}

#[cfg(feature = "comparison")]
#[repr(C)]
pub(super) struct Script<'a> {
    data: *mut c_void,
    read:
        unsafe extern "C" fn(*mut c_void, Value<'a>, *mut RawAddress<'a>, *mut *mut c_void) -> bool,
}

#[cfg(feature = "comparison")]
const _: () = {
    type Reader = Script<'static>;
    assert!(size_of::<Reader>() == 16 && align_of::<Reader>() == 8);
    assert!(offset_of!(Reader, data) == 0 && offset_of!(Reader, read) == 8);
};

#[cfg(feature = "comparison")]
impl<'a> Lookup<'a> for Script<'a> {
    fn pointer(&mut self, value: Value<'a>) -> Result<Option<Memory<'a>>, Error> {
        let mut raw = MaybeUninit::uninit();
        // SAFETY: The script reads one live operand and receives one writable
        // address slot. It retains neither the slot nor its contents.
        if !unsafe { (self.read)(self.data, value, raw.as_mut_ptr(), null_mut()) } {
            return Err(Error::Lookup);
        }
        // SAFETY: Success initializes the address. Any private identity is
        // a live function-local uint array in the same shader.
        Ok(Some(unsafe { memory::decode(raw.assume_init()) }))
    }

    fn plain_value(&mut self, value: Value<'a>) -> Result<Option<Def<'a>>, Error> {
        let mut def = null_mut();
        // SAFETY: The script writes a shader-owned definition or null
        // without retaining the operand or the output slot.
        if !unsafe { (self.read)(self.data, value, null_mut(), &mut def) } {
            return Err(Error::Lookup);
        }
        Ok((!def.is_null()).then_some(Def(def, core::marker::PhantomData)))
    }
}

pub(crate) struct Call<'a, L> {
    pub inst: Instruction<'a>,
    pub count: u32,
    pub returns_void: bool,
    pub int64: bool,
    pub(super) lookup: L,
}

impl<'a, 's> Call<'a, &'s mut Values<'a>> {
    pub(crate) fn new(values: &'s mut Values<'a>, inst: Instruction<'a>, count: u32) -> Self {
        Self {
            inst,
            count,
            returns_void: inst.returns_void(),
            int64: values.int64,
            lookup: values,
        }
    }
}

impl<'a, L: Lookup<'a>> Call<'a, L> {
    pub(crate) fn operand(&self, index: u32) -> Option<Value<'a>> {
        self.inst
            .operands()
            .take(self.count as usize)
            .nth(index as usize)
    }

    pub(crate) fn address(&mut self, index: u32) -> Result<Option<Memory<'a>>, Error> {
        let Some(value) = self.operand(index) else {
            return Ok(None);
        };
        self.lookup.pointer(value)
    }

    pub(crate) fn value(&mut self, index: u32) -> Result<Option<Def<'a>>, Error> {
        let Some(value) = self.operand(index) else {
            return Ok(None);
        };
        self.resolve(value)
    }

    pub(crate) fn resolve(&mut self, value: Value<'a>) -> Result<Option<Def<'a>>, Error> {
        self.lookup.plain_value(value)
    }
}
