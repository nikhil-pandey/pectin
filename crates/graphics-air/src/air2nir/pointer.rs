//! Follow pointer phis back to buffers, private arrays and null arguments.
//! These queries run separately because resolving a global can populate the
//! translator's cache and emit NIR, even when no single root exists.

use super::flow::Destination;
use crate::llvm::{
    Value,
    ir::{Instruction, PointerSource, opcode},
    pointer::{Pointer, Walk},
};
use crate::nir::{LocalType, values::Values};

pub(crate) mod atomic;
pub(crate) mod builtins;
pub(crate) mod lower;
pub(crate) mod memory;
pub(crate) mod offset;

// enum aval_kind in air_analysis.h and the limit for SSBO candidates.
pub(super) const UBO: u32 = 2;
pub(super) const SSBO: u32 = 3;
pub(super) const SHARED: u32 = 4;
pub(crate) const PRIVATE: u32 = 5;
pub(super) const GLOBAL: u32 = 6;
pub(super) const NULL: u32 = 7;
pub(super) const TEXTURE: u32 = 8;
const MAX_CANDIDATES: u32 = 32;
const MAX_DEPTH: u32 = 256;

pub(super) fn memory_kind(kind: u32) -> bool {
    matches!(kind, UBO | SSBO | SHARED | PRIVATE | GLOBAL)
}

// Keep query and allocation order from air2nir.c. A resolving lookup may
// itself create variables or emit instructions before the phi loads.
pub(super) fn define_phi<'a>(cache: &mut Values<'a>, value: Value<'a>) -> bool {
    let b = cache.b;
    if cache.query(value, all_null) {
        // No temporary or incoming edge stores for an all-null phi.
        let entry = cache.create(value, NULL);
        cache.set_resource(entry, u32::MAX);
        return true;
    }
    let Some(root) = cache
        .query(value, root)
        .or_else(|| cache.query(value, candidates))
    else {
        cache
            .error()
            .push(b"phi of pointers into different (or unknown) buffers");
        return false;
    };
    let offset = b.local(LocalType::Uint, 1, c"pphi");
    // A global pointer uses address zero for null.
    let nonnull = (root.kind != GLOBAL && cache.query(value, may_be_null))
        .then(|| b.local(LocalType::Bool, 1, c"pphi_nn"));
    let which = (root.candidates != 0).then(|| b.local(LocalType::Uint, 1, c"pphi_which"));
    cache.phis.push(
        cache.phi_storage,
        value,
        Destination::Pointer(offset, which, nonnull),
    );
    let entry = cache.create_address(value, root);
    cache.set_offset(entry, b.load(offset));
    if let Some(which) = which {
        cache.set_which(entry, b.load(which));
    }
    if let Some(nonnull) = nonnull {
        cache.set_nonnull(entry, b.load(nonnull).predicate());
    }
    cache.count_phi();
    true
}

fn inputs<'m>(inst: Instruction<'m>) -> Option<impl Iterator<Item = Value<'m>>> {
    let (skip, count) = match inst.opcode() {
        opcode::GET_ELEMENT_PTR | opcode::BITCAST | opcode::ADDR_SPACE_CAST => (0, 1),
        opcode::SELECT => (1, 2),
        // LLVM PHINode::getIncomingValue(i) is getOperand(i). Predecessor
        // blocks are separate from this operand list.
        opcode::PHI => (0, usize::MAX),
        _ => return None,
    };
    Some(inst.operands().skip(skip).take(count))
}

impl Pointer {
    fn same_buffer(self, other: Self) -> bool {
        self.kind == other.kind && self.resource == other.resource && self.private == other.private
    }

    fn memory(self) -> bool {
        memory_kind(self.kind)
    }

    fn single_root(self) -> Result<Option<Self>, ()> {
        if self.kind == NULL {
            return Ok(None);
        }
        if !self.memory() || self.candidates != 0 {
            return Err(());
        }
        // Nullability is queried independently after creating the offset phi.
        Ok(Some(Self {
            nullable: false,
            ..self
        }))
    }

    fn mask(self) -> Option<u64> {
        if self.candidates != 0 {
            Some(self.candidates)
        } else if self.kind == SSBO {
            1u64.checked_shl(self.resource)
        } else if self.kind == NULL {
            Some(0)
        } else {
            None
        }
    }
}

// A cycle or null contributes no constraint. An unsupported operand or a
// conflict between two roots rejects the whole walk.
fn single_root<'m>(
    walk: &mut impl Walk<'m>,
    value: Value<'m>,
    depth: u32,
) -> Result<Option<Pointer>, ()> {
    if let Some(pointer) = walk.lookup(value, false) {
        return pointer.single_root();
    }
    if depth > MAX_DEPTH || walk.seen(value, true) {
        return Ok(None);
    }
    let inst = match value.pointer_source() {
        PointerSource::Null | PointerSource::Undef => return Ok(None),
        PointerSource::ArgumentOrConstant => {
            return walk.lookup(value, true).ok_or(())?.single_root();
        }
        PointerSource::Instruction(inst) => inst,
        PointerSource::Other => return Err(()),
    };
    if inst.opcode() == opcode::LOAD {
        // A pointer loaded from an argument buffer is a GPU address.
        return Ok(Some(Pointer {
            kind: GLOBAL,
            ..Pointer::default()
        }));
    }
    let mut found: Option<Pointer> = None;
    // Only the single-root query uses the native 64-incoming-value limit.
    for input in inputs(inst).ok_or(())?.take(64) {
        let Some(root) = single_root(walk, input, depth + 1)? else {
            continue;
        };
        if let Some(previous) = found
            && !previous.same_buffer(root)
        {
            return Err(());
        }
        found = Some(root);
    }
    Ok(found)
}

pub(crate) fn root<'m>(walk: &mut impl Walk<'m>, value: Value<'m>) -> Option<Pointer> {
    single_root(walk, value, 0).ok().flatten()
}

fn candidate_mask<'m>(walk: &mut impl Walk<'m>, value: Value<'m>, depth: u32) -> Option<u64> {
    if let Some(pointer) = walk.lookup(value, false) {
        return pointer.mask();
    }
    let inst = match value.pointer_source() {
        PointerSource::Null | PointerSource::Undef => return Some(0),
        PointerSource::ArgumentOrConstant => return walk.lookup(value, true)?.mask(),
        PointerSource::Instruction(inst) => inst,
        PointerSource::Other => return None,
    };
    if walk.seen(value, depth <= MAX_DEPTH) {
        return Some(0);
    }
    if depth > MAX_DEPTH {
        return None;
    }
    let mut mask = 0;
    for input in inputs(inst)? {
        mask |= candidate_mask(walk, input, depth + 1)?;
    }
    Some(mask)
}

pub(crate) fn candidates<'m>(walk: &mut impl Walk<'m>, value: Value<'m>) -> Option<Pointer> {
    let mask = candidate_mask(walk, value, 0)?;
    (mask != 0 && mask.count_ones() <= MAX_CANDIDATES).then(|| Pointer {
        kind: SSBO,
        resource: mask.trailing_zeros(),
        candidates: mask,
        ..Pointer::default()
    })
}

pub(crate) fn all_null<'m>(walk: &mut impl Walk<'m>, value: Value<'m>) -> bool {
    null_path(walk, value, 0, true)
}

pub(crate) fn may_be_null<'m>(walk: &mut impl Walk<'m>, value: Value<'m>) -> bool {
    null_path(walk, value, 0, false)
}

// An all-null phi needs no storage. Otherwise a single nullable path
// requires a separate predicate phi. Do not resolve symbols in the first
// query, which must inspect only the existing cache.
fn null_path<'m>(walk: &mut impl Walk<'m>, value: Value<'m>, depth: u32, all: bool) -> bool {
    if let Some(pointer) = walk.lookup(value, false) {
        return pointer.kind == NULL || (!all && pointer.memory() && pointer.nullable);
    }
    if walk.seen(value, depth <= MAX_DEPTH) {
        return all;
    }
    if depth > MAX_DEPTH {
        return !all;
    }
    match value.pointer_source() {
        PointerSource::Null => true,
        // Undef may be taken as the other incoming pointer.
        PointerSource::Undef => all,
        PointerSource::ArgumentOrConstant => {
            !all && walk.lookup(value, true).is_some_and(|p| p.kind == NULL)
        }
        PointerSource::Instruction(inst) => {
            let Some(mut inputs) = inputs(inst) else {
                return false;
            };
            if all {
                inputs.all(|input| null_path(walk, input, depth + 1, true))
            } else {
                inputs.any(|input| null_path(walk, input, depth + 1, false))
            }
        }
        PointerSource::Other => false,
    }
}
