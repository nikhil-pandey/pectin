//! Lower pointer comparisons, dynamic selects and incoming pointer-phi values.

use super::{GLOBAL, MAX_CANDIDATES, NULL, Pointer, SSBO, TEXTURE};
use crate::air2nir::icmp;
use crate::nir::{Builder, Def, Local, Pred};
use core::ffi::CStr;

// LLVMIntPredicate values checked in air2nir_passes.cpp.
const EQ: u32 = 32;
const NE: u32 = 33;
const MISSING_VALUE: &CStr = c"internal: null result";

#[derive(Clone, Copy)]
pub(crate) struct Address<'a> {
    pub root: Pointer,
    pub offset: Option<Def<'a>>,
    pub nonnull: Option<Pred<'a>>,
    pub which: Option<Def<'a>>,
}

impl<'a> Address<'a> {
    fn offset(self) -> Result<Def<'a>, &'static CStr> {
        self.offset.ok_or(MISSING_VALUE)
    }

    fn buffer(self, b: Builder<'a>) -> Option<Def<'a>> {
        if self.root.candidates == 0 {
            Some(b.imm_int(self.root.resource as i32))
        } else {
            self.which
        }
    }

    fn present(self, b: Builder<'a>) -> Option<Pred<'a>> {
        Some(match self.root.kind {
            NULL => b.imm_false(),
            // A global pointer's offset is the GPU address. Zero is null.
            GLOBAL => b.ine_imm(self.offset?, 0),
            _ => self.nonnull.unwrap_or_else(|| b.imm_true()),
        })
    }

    fn null_resource(self) -> bool {
        self.root.kind == NULL || (self.root.kind == TEXTURE && self.root.resource == u32::MAX)
    }
}

pub(crate) fn compare<'a>(
    b: Builder<'a>,
    pred: u32,
    x: Address<'a>,
    y: Address<'a>,
) -> Result<Pred<'a>, &'static CStr> {
    let (left, right) = (x.root, y.root);
    let eq = if left.kind == SSBO
        && right.kind == SSBO
        && (left.candidates != 0 || right.candidates != 0)
    {
        if !matches!(pred, EQ | NE) {
            return Err(c"comparison of pointers into one of several buffers");
        }
        let nx = x.present(b).ok_or(MISSING_VALUE)?;
        let ny = y.present(b).ok_or(MISSING_VALUE)?;
        let same_buffer = b.ieq(
            x.buffer(b).ok_or(MISSING_VALUE)?,
            y.buffer(b).ok_or(MISSING_VALUE)?,
        );
        let same = b.iand(same_buffer, b.ieq(x.offset()?, y.offset()?));
        b.select_pred(b.iand(nx, ny), same, b.inot(b.or(nx, ny)))
    } else if (left.memory() && left.nullable) || (right.memory() && right.nullable) {
        if !matches!(pred, EQ | NE)
            || !(left.memory() || left.kind == NULL)
            || !(right.memory() || right.kind == NULL)
        {
            return Err(c"comparison of a pointer that may be null");
        }
        let nx = x.present(b).ok_or(MISSING_VALUE)?;
        let ny = y.present(b).ok_or(MISSING_VALUE)?;
        let both_null = b.inot(b.or(nx, ny));
        if left.memory() && left.same_buffer(right) {
            let same = b.iand(b.iand(nx, ny), b.ieq(x.offset()?, y.offset()?));
            b.or(both_null, same)
        } else {
            both_null
        }
    } else if left.memory() && left.same_buffer(right) {
        return icmp(b, pred, x.offset()?, y.offset()?).ok_or(MISSING_VALUE);
    } else if matches!((left.kind, right.kind), (GLOBAL, NULL) | (NULL, GLOBAL)) {
        let set = if left.kind == GLOBAL { x } else { y }
            .present(b)
            .ok_or(MISSING_VALUE)?;
        return match pred {
            NE => Ok(set),
            EQ => Ok(b.inot(set)),
            _ => Err(c"ordered comparison of a pointer with null"),
        };
    } else {
        // A null texture and a null pointer both denote an absent resource.
        let (x_null, y_null) = (x.null_resource(), y.null_resource());
        let equal = (x_null && y_null)
            || (!x_null && !y_null && left.kind == right.kind && left.resource == right.resource);
        let result = if pred == EQ { equal } else { !equal };
        return Ok(if result { b.imm_true() } else { b.imm_false() });
    };
    Ok(if pred == EQ { eq } else { b.inot(eq) })
}

pub(crate) fn select<'a>(
    b: Builder<'a>,
    cond: Pred<'a>,
    x: Address<'a>,
    y: Address<'a>,
) -> Option<Address<'a>> {
    let (left, right) = (x.root, y.root);
    let (x_null, y_null) = (left.kind == NULL, right.kind == NULL);
    if x_null && y_null {
        return Some(Address {
            root: Pointer {
                kind: NULL,
                resource: u32::MAX,
                ..Pointer::default()
            },
            offset: None,
            nonnull: None,
            which: None,
        });
    }
    if (!x_null && !left.memory()) || (!y_null && !right.memory()) {
        return None;
    }
    let (x_mask, y_mask) = (left.mask().unwrap_or(0), right.mask().unwrap_or(0));
    let fixed = left.candidates == 0 && right.candidates == 0 && left.resource == right.resource;
    let many = if fixed || x_mask == 0 || y_mask == 0 {
        0
    } else {
        x_mask | y_mask
    };
    if many.count_ones() > MAX_CANDIDATES
        || (!x_null && !y_null && many == 0 && !left.same_buffer(right))
    {
        return None;
    }
    // With a null arm, keep the other arm's buffers and selector.
    let mut selected = if x_null { y } else { x };
    if many != 0 {
        selected.root.candidates = many;
        selected.which = Some(b.bcsel(cond, x.buffer(b)?, y.buffer(b)?));
    }
    let x_offset = if x_null { b.imm_int(0) } else { x.offset? };
    let y_offset = if y_null { b.imm_int(0) } else { y.offset? };
    selected.offset = Some(b.bcsel(cond, x_offset, y_offset));
    selected.root.nullable =
        selected.root.kind != GLOBAL && (x_null || y_null || left.nullable || right.nullable);
    selected.nonnull = if selected.root.nullable {
        Some(b.select_pred(cond, x.present(b)?, y.present(b)?))
    } else {
        None
    };
    Some(selected)
}

pub(crate) fn store_phi<'a>(
    b: Builder<'a>,
    root: Pointer,
    incoming: Address<'a>,
    offset: Local<'a>,
    which: Option<Local<'a>>,
    nonnull: Option<Local<'a>>,
) -> Result<(), &'static CStr> {
    let source = incoming.root;
    let null = source.kind == NULL;
    if !null {
        let compatible = if root.candidates != 0 {
            let mask = source.mask().unwrap_or(0);
            mask != 0 && mask & !root.candidates == 0
        } else {
            source.memory() && source.same_buffer(root) && source.candidates == 0
        };
        if !compatible {
            return Err(c"phi of pointers into different buffers");
        }
        if source.nullable && nonnull.is_none() {
            return Err(c"phi of a pointer that may be null, not seen as such");
        }
    }
    b.store(
        offset,
        if null {
            b.imm_int(0)
        } else {
            incoming.offset()?
        },
    );
    if let Some(slot) = which {
        let value = if null {
            b.imm_int(root.resource as i32)
        } else {
            incoming.buffer(b).ok_or(MISSING_VALUE)?
        };
        b.store(slot, value);
    }
    if let Some(slot) = nonnull {
        b.store(slot, incoming.present(b).ok_or(MISSING_VALUE)?.def());
    }
    Ok(())
}
