//! Ordinary LLVM instruction dispatch from air2nir.c. Operand lookup can
//! publish constants and record the first diagnostic, so keep its order.

mod aggregate;
mod calls;
mod memory;

use super::{
    analysis, fcmp, icmp,
    instruction::{self, Index},
    pointer::lower,
    values::VALUE,
};
use crate::air2nir::interface::Outputs;
use crate::llvm::{
    Value,
    ir::{Instruction, opcode::*},
};
use crate::nir::{Def, MAX_COMPONENTS, calls::Calls, values::Values, vector_width};
use core::fmt::Write;

// LLVMFastMathFlags checked in air2nir_passes.cpp.
const NO_NANS: u32 = 1 << 1;
const NO_INFS: u32 = 1 << 2;

fn kind_name(kind: u32) -> &'static str {
    match kind {
        0 => "value",
        1 => "struct",
        2 => "UBO pointer",
        3 => "SSBO pointer",
        4 => "threadgroup pointer",
        5 => "private pointer",
        6 => "address",
        7 => "null pointer",
        8 => "texture",
        9 => "sampler",
        _ => "?",
    }
}

impl<'a> Values<'a> {
    fn result(&mut self, v: Value<'a>, def: Option<Def<'a>>) {
        if let Some(def) = def {
            let entry = self.create(v, VALUE);
            self.set_definition(entry, def);
        } else {
            self.error().push(b"internal: null result");
        }
    }

    fn bitcast(&mut self, inst: Instruction<'a>, source: Value<'a>) {
        let v = inst.value();
        if source.is_pointer() && v.is_pointer() {
            if let Some(entry) = self.get(source) {
                self.copy_value(v, entry);
            }
            return;
        }
        let def = self.plain(source);
        if self.failed() {
            return;
        }
        let (Some(x), Some(src)) = (def, source.value_type()) else {
            self.result(v, None);
            return;
        };
        let dst = inst.result_type();
        let shape = |ty| analysis::shape(ty, self.int64).filter(|shape| shape.supported());
        let (Some(_), Some(target)) = (shape(src.scalar), shape(dst.scalar)) else {
            self.result(v, Some(x));
            return;
        };
        let width = dst.components;
        let bits = target.bits;
        let result = if vector_width(width) {
            instruction::bitcast(
                self.b,
                x,
                width,
                bits,
                analysis::raw_bits(src),
                analysis::raw_bits(dst),
            )
        } else {
            None
        };
        if result.is_none() {
            let _ = write!(
                self.error(),
                "bitcast between {} x {}-bit and {width} x {bits}-bit values",
                x.components(),
                x.bits()
            );
            return;
        }
        self.result(v, result);
    }

    fn compare_int(&mut self, v: Value<'a>, pred: u32, x: Value<'a>, y: Value<'a>) {
        let left = self.get(x);
        let right = self.get(y);
        if self.failed() {
            return;
        }
        if let (Some(a), Some(b)) = (left, right)
            && (self.kind(a) != VALUE || self.kind(b) != VALUE)
        {
            match lower::compare(self.b, pred, self.address(a), self.address(b)) {
                Ok(result) => self.result(v, Some(result.def())),
                Err(message) => self.error().push(message.to_bytes()),
            }
        } else if let (Some(x), Some(y)) = (self.plain(x), self.plain(y)) {
            self.result(v, icmp(self.b, pred, x, y).map(|p| p.def()));
        }
    }

    fn select(&mut self, v: Value<'a>, cond: Value<'a>, x: Value<'a>, y: Value<'a>) {
        if let Some(test) = cond.constant_uint() {
            // Non-numeric values are selected without resolving the unused
            // arm. Numeric operands still go through the normal bcsel path.
            if let Some(entry) = self.get(if test != 0 { x } else { y })
                && self.kind(entry) != VALUE
            {
                self.copy_value(v, entry);
                return;
            }
        } else if v.is_pointer() {
            let left = self.get(x);
            let right = self.get(y);
            let condition = self.plain(cond);
            if self.failed() {
                return;
            }
            let (Some(x), Some(y), Some(cond)) = (left, right, condition) else {
                self.result(v, None);
                return;
            };
            let (x, y) = (self.address(x), self.address(y));
            if let Some(selected) = lower::select(self.b, cond.predicate(), x, y) {
                self.publish_address(v, selected);
            } else {
                let _ = write!(
                    self.error(),
                    "select between pointers into different buffers ({} {}, {} {})",
                    kind_name(x.root.kind),
                    x.root.resource as i32,
                    kind_name(y.root.kind),
                    y.root.resource as i32,
                );
            }
            return;
        }
        if let (Some(cond), Some(x), Some(y)) = (self.plain(cond), self.plain(x), self.plain(y))
            && !self.failed()
        {
            self.result(v, Some(self.b.bcsel(cond.predicate(), x, y)));
        }
    }

    fn element(
        &mut self,
        v: Value<'a>,
        vector: Value<'a>,
        insert: Option<Value<'a>>,
        idx: Value<'a>,
    ) {
        let vector = self.plain(vector);
        let element = insert.and_then(|value| self.plain(value));
        if self.failed() {
            return;
        }
        let mut lane = 0;
        let index = if let Some(constant) = idx.constant_uint() {
            // nir_swizzle stores each extracted source lane in one byte.
            lane = if insert.is_some() {
                constant as u32
            } else {
                u32::from(constant as u8)
            };
            Index::Constant(lane)
        } else {
            self.plain(idx).map_or(Index::Constant(0), Index::Dynamic)
        };
        if let Some(def) = vector.and_then(|v| instruction::element(self.b, v, element, index)) {
            self.result(v, Some(def));
        } else {
            let _ = write!(self.error(), "vector element index {lane} out of range");
        }
    }

    fn shuffle(&mut self, inst: Instruction<'a>, x: Value<'a>, y: Value<'a>) {
        let (x, y) = (self.plain(x), self.plain(y));
        if self.failed() {
            return;
        }
        let mut mask = [0; MAX_COMPONENTS];
        let (count, undef) = inst.shuffle_mask(&mut mask);
        if vector_width(count)
            && let (Some(x), Some(y)) = (x, y)
            && let Some(def) = instruction::shuffle(self.b, x, y, &mask[..count as usize], undef)
        {
            self.result(inst.value(), Some(def));
        } else {
            let _ = write!(self.error(), "unsupported shuffle of {count} components");
        }
    }

    pub(crate) fn emit_instruction(
        &mut self,
        inst: Instruction<'a>,
        outputs: &Outputs<'a>,
        calls: &mut Calls<'a>,
    ) -> bool {
        let op = inst.opcode();
        if op == PHI {
            return self.define_phi(inst.value());
        }
        let info = self.info();
        info.instructions = info.instructions.wrapping_add(1);
        // Clear both controls on instructions without flags. For floating
        // point operations preserve each exception unless LLVM excludes it.
        let flags = inst.fast_math();
        self.b.preserve(
            flags.is_some_and(|f| f & NO_NANS == 0),
            flags.is_some_and(|f| f & NO_INFS == 0),
        );
        if op == CALL {
            self.emit_call(inst, calls);
        } else if self.dispatch(inst, outputs).is_none() {
            let _ = write!(
                self.error(),
                "LLVM instruction opcode {op} not supported yet"
            );
        }
        !self.failed()
    }

    fn dispatch(&mut self, inst: Instruction<'a>, outputs: &Outputs<'a>) -> Option<()> {
        let v = inst.value();
        let op = inst.opcode();
        let mut args = inst.operands();
        match op {
            ADD..=XOR => {
                if let (Some(x), Some(y)) = (self.plain(args.next()?), self.plain(args.next()?)) {
                    self.result(v, instruction::binary(self.b, op, x, y));
                }
            }
            FNEG | SI_TO_FP | UI_TO_FP | FP_TO_SI | FP_TO_UI => {
                if let Some(x) = self.plain(args.next()?) {
                    let bits = analysis::shape(inst.result_type().scalar, self.int64)
                        .filter(|s| s.supported())
                        .map_or(32, |s| s.bits);
                    self.result(v, instruction::unary(self.b, op, x, bits));
                }
            }
            FP_EXT | FP_TRUNC | ZEXT | SEXT | TRUNC => {
                if let Some(shape) =
                    analysis::shape(inst.result_type().scalar, self.int64).filter(|s| s.supported())
                {
                    if let Some(x) = self.plain(args.next()?) {
                        self.result(v, instruction::unary(self.b, op, x, shape.bits));
                    }
                } else {
                    self.error().push(b"unsupported cast result type");
                }
            }
            BITCAST => self.bitcast(inst, args.next()?),
            FCMP => {
                if let (Some(x), Some(y)) = (self.plain(args.next()?), self.plain(args.next()?)) {
                    self.result(v, fcmp(self.b, inst.comparison()?, x, y).map(|p| p.def()));
                }
            }
            ICMP => self.compare_int(v, inst.comparison()?, args.next()?, args.next()?),
            SELECT => self.select(v, args.next()?, args.next()?, args.next()?),
            EXTRACT_ELEMENT => self.element(v, args.next()?, None, args.next()?),
            INSERT_ELEMENT => self.element(v, args.next()?, Some(args.next()?), args.next()?),
            SHUFFLE_VECTOR => self.shuffle(inst, args.next()?, args.next()?),
            ALLOCA => self.alloca(inst, args.next()?),
            EXTRACT_VALUE => self.extract_value(inst, args.next()?),
            INSERT_VALUE => self.insert_value(inst, args.next()?, args.next()?),
            GET_ELEMENT_PTR => self.get_element_ptr(v, args.next()?),
            LOAD => self.load(inst, args.next()?),
            STORE => self.store(inst, args.next()?, args.next()?),
            RETURN => {
                if let Some(value) = args.next() {
                    self.return_value(outputs, value);
                }
            }
            FREEZE => {
                if let Some(entry) = self.get(args.next()?) {
                    self.copy_value(v, entry);
                }
            }
            _ => return None,
        }
        Some(())
    }
}
