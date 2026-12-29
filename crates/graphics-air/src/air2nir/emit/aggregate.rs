//! Assemble return structs and clip-distance arrays in the shader value cache.

use crate::air2nir::values::AGGREGATE;
use crate::llvm::{Value, ir::Instruction};
use crate::nir::{
    Def,
    values::{MEMBERS, Outputs, Values},
};
use core::fmt::Write;

fn clip_count(value: Value<'_>, member: Option<u32>) -> Option<u32> {
    value.float_array(member).filter(|n| (1..=8).contains(n))
}

impl<'a> Values<'a> {
    pub(super) fn extract_value(&mut self, inst: Instruction<'a>, base: Value<'a>) {
        let aggregate = self.get(base).filter(|a| self.kind(*a) == AGGREGATE);
        let (Some(entry), &[index]) = (aggregate, inst.indices()) else {
            self.error().push(b"unsupported extractvalue");
            return;
        };
        if index >= MEMBERS as u32 {
            let _ = write!(self.error(), "extractvalue index {index} too large");
            return;
        }
        self.result(inst.value(), self.member(entry, index as usize));
    }

    fn clip_vector(&self, count: u32) -> Def<'a> {
        // Mesa pads a six- or seven-component vector up to eight lanes.
        self.b.undef(if count > 5 { 8 } else { count }, 32)
    }

    fn clip_insert(&self, vector: Def<'a>, x: Def<'a>, count: u32, index: u32) -> Option<Def<'a>> {
        if count == 1 {
            Some(x)
        } else if index < vector.components() {
            Some(self.b.vector_insert_imm(vector, x, index))
        } else {
            // Operand lookup can supply a scalar undef after a diagnostic.
            None
        }
    }

    pub(super) fn insert_value(
        &mut self,
        inst: Instruction<'a>,
        base: Value<'a>,
        value: Value<'a>,
    ) {
        let v = inst.value();
        let indices = inst.indices();
        if let &[index] = indices
            && let Some(count) = clip_count(v, None)
        {
            let vector = if base.undef_or_poison() {
                Some(self.clip_vector(count))
            } else {
                self.plain(base)
            };
            let x = self.plain(value);
            if let (Some(vector), Some(x)) = (vector, x)
                && let Some(def) = self.clip_insert(vector, x, count, index)
            {
                self.result(v, Some(def));
            }
            return;
        }

        // The record exists even if an index or a later lookup fails.
        let entry = self.create(v, AGGREGATE);
        let (Some(fields), &[member, ..]) = (v.struct_types(), indices) else {
            self.error().push(b"unsupported insertvalue");
            return;
        };
        let count = fields.len();
        self.set_count(entry, count as u32);
        if count > MEMBERS || member as usize >= MEMBERS {
            let _ = write!(self.error(), "struct with {count} members (max {MEMBERS})");
            return;
        }
        if !base.undef_or_poison() {
            let Some(source) = self.get(base).filter(|a| self.kind(*a) == AGGREGATE) else {
                self.error().push(b"insertvalue into a non-aggregate");
                return;
            };
            self.copy_members(entry, source);
        }
        if indices.len() == 1 {
            let def = self.plain(value);
            self.set_member(entry, member, def);
        } else if let &[_, index] = indices
            && let Some(count) = clip_count(v, Some(member))
        {
            let x = self.plain(value);
            let vector = self
                .member(entry, member as usize)
                .unwrap_or_else(|| self.clip_vector(count));
            if let Some(def) = x.and_then(|x| self.clip_insert(vector, x, count, index)) {
                self.set_member(entry, member, Some(def));
            }
        }
        // Other nested inserts can describe padding. Preserve every field.
    }

    pub(super) fn return_value(&mut self, outputs: &Outputs<'a>, value: Value<'a>) {
        if outputs.len() == 1 && value.struct_types().is_none() {
            let def = self.plain(value);
            self.store_output(outputs, 0, def);
            return;
        }
        let Some(entry) = self
            .get(value)
            .filter(|a| self.kind(*a) == AGGREGATE && self.count(*a) as usize >= outputs.len())
        else {
            self.error().push(b"unsupported return value");
            return;
        };
        for index in 0..outputs.len() {
            self.store_output(outputs, index, self.member(entry, index));
        }
    }
}
