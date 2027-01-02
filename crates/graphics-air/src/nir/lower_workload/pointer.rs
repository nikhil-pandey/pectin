//! Pointer cases and the emit_inst and emit_cfg branches at f1935f6.
#![forbid(unsafe_code)]

use super::reference::icmp;
use crate::air2nir::pointer::lower::Address;
use crate::llvm::pointer::{Pointer, PrivateVariable};
use crate::nir::{Builder, Def, Local, Pred};
use core::ffi::CStr;

// enum aval_kind in air_analysis.h.
const UBO: u32 = 2;
const SSBO: u32 = 3;
const SHARED: u32 = 4;
const PRIVATE: u32 = 5;
const GLOBAL: u32 = 6;
const NULL: u32 = 7;
const TEXTURE: u32 = 8;
const SAMPLER: u32 = 9;
const EQ: u32 = 32;
const NE: u32 = 33;

static PRIVATE_SLOTS: [i32; 2] = [0; 2];

// (kind, resource, candidate bits, nullable, private slot)
const POINTERS: &[(u32, u32, u64, bool, Option<usize>)] = &[
    (NULL, u32::MAX, 0, false, None),
    (UBO, 1, 0, false, None),
    (UBO, 1, 0, true, None),
    (SSBO, 1, 0, false, None),
    (SSBO, 1, 0, true, None),
    (SSBO, 2, 0, false, None),
    (SSBO, 63, 0, false, None),
    (SSBO, 64, 0, false, None),
    (SSBO, 1, 6, false, None),
    (SSBO, 1, 6, true, None),
    (SSBO, 0, u32::MAX as u64, false, None),
    (SHARED, 0, 0, false, None),
    (PRIVATE, 0, 0, false, Some(0)),
    (PRIVATE, 0, 0, false, Some(1)),
    (GLOBAL, 0, 0, false, None),
    (TEXTURE, u32::MAX, 0, false, None),
    (TEXTURE, 1, 0, true, None),
    (SAMPLER, 1, 0, false, None),
];
pub(super) const ROOTS: usize = POINTERS.len();

pub(super) fn root(index: usize) -> Pointer {
    let (kind, resource, candidates, nullable, slot) = POINTERS[index];
    let private = slot
        .map(|i| PrivateVariable::identity(&PRIVATE_SLOTS[i]))
        .unwrap_or_default();
    Pointer {
        kind,
        resource,
        candidates,
        nullable,
        private,
    }
}

pub(super) fn is_memory(a: Pointer) -> bool {
    matches!(a.kind, UBO | SSBO | SHARED | PRIVATE | GLOBAL)
}

pub(super) fn address<'a>(b: Builder<'a>, index: usize, offset: Def<'a>) -> Address<'a> {
    let root = root(index);
    Address {
        root,
        offset: is_memory(root).then_some(offset),
        nonnull: root.nullable.then(|| b.undef(1, 1).predicate()),
        which: (root.candidates != 0).then(|| b.undef(1, 32)),
    }
}

fn nonnull<'a>(b: Builder<'a>, a: Address<'a>) -> Pred<'a> {
    match a.root.kind {
        NULL => b.imm_false(),
        GLOBAL => b.ine_imm(a.offset.unwrap(), 0),
        _ => a.nonnull.unwrap_or_else(|| b.imm_true()),
    }
}

fn which<'a>(b: Builder<'a>, a: Address<'a>) -> Def<'a> {
    if a.root.candidates != 0 {
        a.which.unwrap()
    } else {
        b.imm_int(a.root.resource as i32)
    }
}

fn candidates(a: Pointer) -> u64 {
    if a.candidates != 0 {
        return a.candidates;
    }
    if a.kind == SSBO && a.resource < 64 {
        1 << a.resource
    } else {
        0
    }
}

fn same(a: Pointer, b: Pointer) -> bool {
    a.kind == b.kind && a.resource == b.resource && a.private == b.private
}

pub(super) fn compare<'a>(
    b: Builder<'a>,
    pred: u32,
    x: Address<'a>,
    y: Address<'a>,
) -> Result<Pred<'a>, &'static CStr> {
    let (a, z) = (x.root, y.root);
    let mx = is_memory(a);
    let my = is_memory(z);
    if a.kind == SSBO && z.kind == SSBO && (a.candidates != 0 || z.candidates != 0) {
        if !matches!(pred, EQ | NE) {
            return Err(c"comparison of pointers into one of several buffers");
        }
        let nx = nonnull(b, x);
        let ny = nonnull(b, y);
        let same = b.iand(
            b.ieq(which(b, x), which(b, y)),
            b.ieq(x.offset.unwrap(), y.offset.unwrap()),
        );
        let equal = b.select_pred(b.iand(nx, ny), same, b.inot(b.or(nx, ny)));
        return Ok(if pred == EQ { equal } else { b.inot(equal) });
    }
    if (mx && x.nonnull.is_some()) || (my && y.nonnull.is_some()) {
        if !matches!(pred, EQ | NE) || (!mx && a.kind != NULL) || (!my && z.kind != NULL) {
            return Err(c"comparison of a pointer that may be null");
        }
        let nx = nonnull(b, x);
        let ny = nonnull(b, y);
        let both_null = b.inot(b.or(nx, ny));
        let mut equal = both_null;
        if mx && my && same(a, z) {
            equal = b.or(
                both_null,
                b.iand(b.iand(nx, ny), b.ieq(x.offset.unwrap(), y.offset.unwrap())),
            );
        }
        return Ok(if pred == EQ { equal } else { b.inot(equal) });
    }
    if mx && my && same(a, z) {
        return Ok(icmp(b, pred, x.offset.unwrap(), y.offset.unwrap()).unwrap());
    }
    if (a.kind == GLOBAL && z.kind == NULL) || (a.kind == NULL && z.kind == GLOBAL) {
        let set = nonnull(b, if a.kind == GLOBAL { x } else { y });
        if !matches!(pred, EQ | NE) {
            return Err(c"ordered comparison of a pointer with null");
        }
        return Ok(if pred == NE { set } else { b.inot(set) });
    }
    let nx = a.kind == NULL || (a.kind == TEXTURE && a.resource == u32::MAX);
    let ny = z.kind == NULL || (z.kind == TEXTURE && z.resource == u32::MAX);
    let eq = (nx && ny) || (!nx && !ny && a.kind == z.kind && a.resource == z.resource);
    Ok(if (pred == EQ) == eq {
        b.imm_true()
    } else {
        b.imm_false()
    })
}

pub(super) fn select<'a>(
    b: Builder<'a>,
    cond: Pred<'a>,
    x: Address<'a>,
    y: Address<'a>,
) -> Option<Address<'a>> {
    let xn = x.root.kind == NULL;
    let yn = y.root.kind == NULL;
    if xn && yn {
        return Some(x);
    }
    let many = if xn
        || yn
        || (x.root.candidates == 0 && y.root.candidates == 0 && x.root.resource == y.root.resource)
        || candidates(x.root) == 0
        || candidates(y.root) == 0
    {
        0
    } else {
        candidates(x.root) | candidates(y.root)
    };
    if (!is_memory(x.root) && !xn)
        || (!is_memory(y.root) && !yn)
        || many.count_ones() > 32
        || (!xn && !yn && many == 0 && !same(x.root, y.root))
    {
        return None;
    }
    let mut out = if xn { y } else { x };
    if many != 0 {
        out.root.candidates = many;
        out.which = Some(b.bcsel(cond, which(b, x), which(b, y)));
    }
    let offset = |a: Address<'a>| a.offset.unwrap_or_else(|| b.imm_int(0));
    out.offset = Some(b.bcsel(cond, offset(x), offset(y)));
    out.nonnull = (out.root.kind != GLOBAL
        && (xn || yn || x.nonnull.is_some() || y.nonnull.is_some()))
    .then(|| b.select_pred(cond, nonnull(b, x), nonnull(b, y)));
    out.root.nullable = out.nonnull.is_some();
    Some(out)
}

pub(super) fn store_phi<'a>(
    b: Builder<'a>,
    target: Pointer,
    src: Address<'a>,
    offset: Local<'a>,
    selector: Option<Local<'a>>,
    nn: Option<Local<'a>>,
) -> Result<(), &'static CStr> {
    if src.root.kind == NULL {
        b.store(offset, b.imm_int(0));
        if let Some(var) = selector {
            b.store(var, b.imm_int(target.resource as i32));
        }
        if let Some(var) = nn {
            b.store(var, b.imm_false().def());
        }
        return Ok(());
    }
    let incompatible = if target.candidates != 0 {
        candidates(src.root) == 0 || candidates(src.root) & !target.candidates != 0
    } else {
        !is_memory(src.root) || !same(src.root, target) || src.root.candidates != 0
    };
    if incompatible {
        return Err(c"phi of pointers into different buffers");
    }
    if src.nonnull.is_some() && nn.is_none() {
        return Err(c"phi of a pointer that may be null, not seen as such");
    }
    b.store(offset, src.offset.unwrap());
    if let Some(var) = selector {
        b.store(var, which(b, src));
    }
    if let Some(var) = nn {
        b.store(var, nonnull(b, src).def());
    }
    Ok(())
}
