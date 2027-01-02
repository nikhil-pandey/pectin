//! Operand resolution for memory builtins and arithmetic calls.

use super::{Def, values::Values};
use crate::air2nir::pointer::{builtins::Error, memory::Memory};
use crate::llvm::{Value, ir::Instruction};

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
