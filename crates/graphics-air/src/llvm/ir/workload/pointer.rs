//! Pointer walks from graphics/compiler/air2nir.c at c5e66b8. The two
//! walkers share immutable LLVM values and keep separate lazy caches.
use super::super::{
    Handle, Instruction, LLVMIsAArgument, LLVMIsAConstantExpr, LLVMIsAConstantPointerNull,
    LLVMIsAGlobalVariable, LLVMIsAPoisonValue, LLVMIsAUndefValue, Value, opcode,
};
use super::{Function, analysis};
use crate::air2nir::pointer;
use crate::llvm::pointer::{Pointer, PrivateVariable, Walk};
use std::collections::{HashMap, HashSet};
use std::vec::Vec;

// Keep the original pointer kind numbers independent of the translator.
const UBO: u32 = 2;
const SSBO: u32 = 3;
const SHARED: u32 = 4;
const PRIVATE: u32 = 5;
const GLOBAL: u32 = 6;
const NULL: u32 = 7;
const TEXTURE: u32 = 8;

fn memory(p: Pointer) -> bool {
    matches!(p.kind, UBO | SSBO | SHARED | PRIVATE | GLOBAL)
}

fn null(value: Value<'_>) -> bool {
    // SAFETY: Each query borrows a live pointer operand in the fixture.
    unsafe { !LLVMIsAConstantPointerNull(value.0).is_null() }
}

fn undefined(value: Value<'_>) -> bool {
    // SAFETY: LLVM's class checks accept every live operand.
    unsafe { !LLVMIsAUndefValue(value.0).is_null() || !LLVMIsAPoisonValue(value.0).is_null() }
}

fn symbol(value: Value<'_>) -> bool {
    // SAFETY: The module owns each inspected LLVM value for the whole walk.
    unsafe {
        !LLVMIsAArgument(value.0).is_null()
            || !LLVMIsAGlobalVariable(value.0).is_null()
            || !LLVMIsAConstantExpr(value.0).is_null()
    }
}

fn inputs(inst: Instruction<'_>, limit: usize) -> Option<Vec<Value<'_>>> {
    use opcode::*;
    let mut ops = inst.operands();
    match inst.opcode() {
        GET_ELEMENT_PTR | BITCAST | ADDR_SPACE_CAST => Some(std::vec![ops.next().unwrap()]),
        SELECT => Some(std::vec![ops.nth(1).unwrap(), ops.next().unwrap()]),
        PHI => Some(inst.incoming().take(limit).collect()),
        _ => None,
    }
}

#[derive(Default, Clone)]
struct Cache {
    vals: HashMap<Handle, Pointer>,
    seen: HashSet<Handle>,
    resolved: usize,
}

impl<'m> Walk<'m> for Cache {
    fn lookup(&mut self, value: Value<'m>, resolve: bool) -> Option<Pointer> {
        if let Some(&p) = self.vals.get(&value.0) {
            return Some(p);
        }
        if !resolve {
            return None;
        }
        self.resolved += 1;
        // SAFETY: The fixture resolves only LLVM globals and constant expressions.
        if unsafe {
            LLVMIsAGlobalVariable(value.0).is_null() && LLVMIsAConstantExpr(value.0).is_null()
        } {
            return None;
        }
        let p = Pointer {
            kind: PRIVATE,
            private: PrivateVariable::fixture(value),
            ..Pointer::default()
        };
        self.vals.insert(value.0, p);
        Some(p)
    }

    fn seen(&mut self, value: Value<'m>, record: bool) -> bool {
        if record {
            !self.seen.insert(value.0)
        } else {
            self.seen.contains(&value.0)
        }
    }
}

fn memory_root(p: Pointer) -> Result<Option<Pointer>, ()> {
    if p.kind == NULL {
        return Ok(None);
    }
    if !memory(p) || p.candidates != 0 {
        return Err(());
    }
    Ok(Some(Pointer {
        kind: p.kind,
        resource: p.resource,
        private: p.private,
        ..Pointer::default()
    }))
}

impl Cache {
    // A cycle or null adds no constraint. Any unsupported input or conflict
    // rejects the entire walk. Only this query limits the number of phi inputs.
    fn root(&mut self, value: Value<'_>, depth: usize) -> Result<Option<Pointer>, ()> {
        if let Some(&p) = self.vals.get(&value.0) {
            return memory_root(p);
        }
        if depth > 256 || !self.seen.insert(value.0) || null(value) || undefined(value) {
            return Ok(None);
        }
        if symbol(value) {
            return memory_root(self.lookup(value, true).ok_or(())?);
        }
        let inst = value.instruction().ok_or(())?;
        if inst.opcode() == opcode::LOAD {
            return Ok(Some(Pointer {
                kind: GLOBAL,
                ..Pointer::default()
            }));
        }
        let mut found = None;
        for input in inputs(inst, 64).ok_or(())? {
            if let Some(root) = self.root(input, depth + 1)? {
                if found.is_some() && found != Some(root) {
                    return Err(());
                }
                found = Some(root);
            }
        }
        Ok(found)
    }

    fn candidates(&mut self, value: Value<'_>, depth: usize, mask: &mut u64) -> bool {
        let mut p = self.vals.get(&value.0).copied();
        if p.is_none() {
            if null(value) || undefined(value) {
                return true;
            }
            if symbol(value) {
                p = self.lookup(value, true);
                if p.is_none() {
                    return false;
                }
            }
        }
        if let Some(p) = p {
            let bits = if p.candidates != 0 {
                p.candidates
            } else if p.kind == SSBO && p.resource < 64 {
                1u64 << p.resource
            } else {
                0
            };
            *mask |= bits;
            return p.kind == NULL || bits != 0;
        }
        if self.seen.contains(&value.0) {
            return true;
        }
        if depth > 256 {
            return false;
        }
        let Some(inst) = value.instruction() else {
            return false;
        };
        self.seen.insert(value.0);
        inputs(inst, usize::MAX)
            .is_some_and(|ops| ops.into_iter().all(|v| self.candidates(v, depth + 1, mask)))
    }

    fn all_null(&mut self, value: Value<'_>, depth: usize) -> bool {
        if let Some(p) = self.vals.get(&value.0) {
            return p.kind == NULL;
        }
        if self.seen.contains(&value.0) {
            return true;
        }
        if depth > 256 {
            return false;
        }
        self.seen.insert(value.0);
        if null(value) || undefined(value) {
            return true;
        }
        value
            .instruction()
            .and_then(|i| inputs(i, usize::MAX))
            .is_some_and(|ops| ops.into_iter().all(|v| self.all_null(v, depth + 1)))
    }

    fn may_be_null(&mut self, value: Value<'_>, depth: usize) -> bool {
        if let Some(&p) = self.vals.get(&value.0) {
            return p.kind == NULL || (memory(p) && p.nullable);
        }
        if self.seen.contains(&value.0) {
            return false;
        }
        if depth > 256 {
            return true;
        }
        self.seen.insert(value.0);
        if null(value) {
            return true;
        }
        if undefined(value) {
            return false;
        }
        if symbol(value) {
            return self.lookup(value, true).is_some_and(|p| p.kind == NULL);
        }
        value
            .instruction()
            .and_then(|i| inputs(i, usize::MAX))
            .is_some_and(|ops| ops.into_iter().any(|v| self.may_be_null(v, depth + 1)))
    }

    fn compare(mut self, value: Value<'_>) {
        let mut actual = self.clone();
        assert_eq!(
            self.all_null(value, 0),
            pointer::all_null(&mut actual, value)
        );
        assert_eq!(self.resolved, actual.resolved);

        self.seen.clear();
        actual.seen.clear();
        let expected = self.root(value, 0).ok().flatten();
        assert!(expected == pointer::root(&mut actual, value));
        assert_eq!(self.resolved, actual.resolved);

        self.seen.clear();
        actual.seen.clear();
        let mut mask = 0;
        let found = self.candidates(value, 0, &mut mask) && mask != 0 && mask.count_ones() <= 32;
        let expected = found.then(|| Pointer {
            kind: SSBO,
            resource: mask.trailing_zeros(),
            candidates: mask,
            ..Pointer::default()
        });
        assert!(expected == pointer::candidates(&mut actual, value));
        assert_eq!(self.resolved, actual.resolved);

        self.seen.clear();
        actual.seen.clear();
        assert_eq!(
            self.may_be_null(value, 0),
            pointer::may_be_null(&mut actual, value)
        );
        assert_eq!(self.resolved, actual.resolved);
    }
}

pub(super) fn compare(function: Function<'_>, value: Value<'_>) -> usize {
    let bindings = [
        (SSBO, 0, 0, false),
        (NULL, 0, 0, false),
        (UBO, 0, 0, false),
        (PRIVATE, 0, 0, false),
        (SHARED, 0, 0, false),
        (TEXTURE, 0, 0, false),
        (SSBO, 63, 0, true),
        (SSBO, 0, 0xffff_ffff, false),
        (SSBO, 0, 0x1_ffff_ffff, false),
    ];
    let mut walks = 0;
    for (kind, resource, candidates, nullable) in bindings {
        let mut cache = Cache::default();
        for (slot, arg) in function
            .params()
            .filter(|&arg| analysis::is_pointer(arg))
            .enumerate()
        {
            let mut p = Pointer {
                kind,
                resource,
                candidates,
                nullable,
                ..Pointer::default()
            };
            if kind == PRIVATE {
                p.private = PrivateVariable::fixture(arg);
            } else if kind == SSBO {
                p.resource = p.resource.wrapping_add(slot as u32);
            }
            cache.vals.insert(arg.0, p);
        }
        cache.compare(value);
        walks += 4;
    }
    walks
}
