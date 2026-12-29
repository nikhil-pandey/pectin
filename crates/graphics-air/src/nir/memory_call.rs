//! Operand resolution for memory builtins and arithmetic calls.

use super::{Builder, Def};
#[cfg(feature = "comparison")]
use super::{memory, pointer::RawAddress};
use crate::air2nir::pointer::{
    builtins::{self, Effects, Error},
    memory::Memory,
};
use crate::llvm::{Value, ir::Instruction};
use core::ffi::{c_char, c_void};
#[cfg(feature = "comparison")]
use core::mem::MaybeUninit;
use core::mem::offset_of;
use core::ptr::{null, null_mut};

#[cfg(not(feature = "comparison"))]
pub(super) type Lookup<'a> = super::values::Values<'a>;

#[cfg(feature = "comparison")]
#[repr(C)]
pub(super) struct Lookup<'a> {
    data: *mut c_void,
    read:
        unsafe extern "C" fn(*mut c_void, Value<'a>, *mut RawAddress<'a>, *mut *mut c_void) -> bool,
}

#[cfg(feature = "comparison")]
const _: () = {
    type Reader = Lookup<'static>;
    assert!(size_of::<Reader>() == 16 && align_of::<Reader>() == 8);
    assert!(offset_of!(Reader, data) == 0 && offset_of!(Reader, read) == 8);
};

pub(crate) struct Call<'a> {
    pub inst: Instruction<'a>,
    pub count: u32,
    pub returns_void: bool,
    pub int64: bool,
    pub(super) lookup: Lookup<'a>,
}

impl<'a> Call<'a> {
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
        #[cfg(not(feature = "comparison"))]
        {
            let memory = self.lookup.memory(value);
            (!self.lookup.failed())
                .then_some(memory)
                .ok_or(Error::Lookup)
        }
        #[cfg(feature = "comparison")]
        {
            let mut raw = MaybeUninit::uninit();
            // SAFETY: The synchronous lookup receives a live operand and one
            // writable address slot. No definition slot is needed in this mode.
            if !unsafe { (self.lookup.read)(self.lookup.data, value, raw.as_mut_ptr(), null_mut()) }
            {
                return Err(Error::Lookup);
            }
            // SAFETY: A successful callback initializes the full address. Any
            // private identity is a live local uint array in this shader.
            Ok(Some(unsafe { memory::decode(raw.assume_init()) }))
        }
    }

    pub(crate) fn value(&mut self, index: u32) -> Result<Option<Def<'a>>, Error> {
        let Some(value) = self.operand(index) else {
            return Ok(None);
        };
        self.resolve(value)
    }

    pub(crate) fn resolve(&mut self, value: Value<'a>) -> Result<Option<Def<'a>>, Error> {
        #[cfg(not(feature = "comparison"))]
        {
            let def = self.lookup.plain(value);
            (!self.lookup.failed()).then_some(def).ok_or(Error::Lookup)
        }
        #[cfg(feature = "comparison")]
        {
            let mut def = null_mut();
            // SAFETY: The callback writes a shader-owned definition or null and
            // retains neither the output slot nor the borrowed LLVM operand.
            if !unsafe { (self.lookup.read)(self.lookup.data, value, null_mut(), &mut def) } {
                return Err(Error::Lookup);
            }
            Ok((!def.is_null()).then_some(Def(def, core::marker::PhantomData)))
        }
    }
}

#[repr(C)]
struct ResultSlot {
    value: *mut c_void,
    error: *const c_char,
    handled: bool,
    writes_memory: bool,
    writes_addresses: bool,
}

const _: () = {
    assert!(size_of::<ResultSlot>() == 24 && align_of::<ResultSlot>() == 8);
    assert!(offset_of!(ResultSlot, error) == 8 && offset_of!(ResultSlot, handled) == 16);
    assert!(offset_of!(ResultSlot, writes_memory) == 17);
    assert!(offset_of!(ResultSlot, writes_addresses) == 18);
};

/// # Safety
/// Supply the current exclusive builder, an immutable LLVM call with its
/// argument count and a value cache as for mf_air_get. The comparison
/// lookup initializes its requested slot synchronously on success. Addresses
/// and definitions obey mf_air_load and mf_air_store throughout the call.
// SAFETY: Sole definition of mf_air_memory_call in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_memory_call<'a>(
    b: Builder<'a>,
    value: Value<'a>,
    count: u32,
    returns_void: bool,
    int64: bool,
    lookup: Lookup<'a>,
) -> ResultSlot {
    let mut effects = Effects::default();
    let result = value.instruction().ok_or(Error::Other).and_then(|inst| {
        let mut call = Call {
            inst,
            count,
            returns_void,
            int64,
            lookup,
        };
        builtins::emit(b, &mut call, &mut effects)
    });
    ResultSlot {
        value: effects.value.map_or(null_mut(), |def| def.0),
        error: match result {
            Err(Error::Message(message)) => message.as_ptr(),
            _ => null(),
        },
        handled: !matches!(result, Err(Error::Other)),
        writes_memory: effects.writes_memory,
        writes_addresses: effects.writes_addresses,
    }
}
