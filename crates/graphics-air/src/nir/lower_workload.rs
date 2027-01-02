//! Serialized AIR lowering comparisons from tests/graphics/test_air_lower.c.
use super::{
    Builder, Def, LocalType, MAX_COMPONENTS, Pred,
    fixture::{Shader, flags, with_glsl},
};
use crate::air2nir::{self, BitOp, instruction as inst, intrinsic as call, pointer::lower};
use crate::llvm::pointer::Pointer;
use core::ffi::CStr;

mod cases;
mod instruction;
mod intrinsic;
mod pointer;
mod reference;

#[derive(Clone, Copy, Debug)]
enum Operation<'n> {
    Shift,
    Count(Count),
    Hyperbolic(u8),
    Pack(&'n str),
    Fcmp(u32),
    Icmp(u32),
    Convert(u8, u8, u32),
    Intrinsic(Intrinsic<'n>),
    Binary(u32),
    Unary(u32, u32),
    Bitcast {
        count: u32,
        bits: u32,
        source: u32,
        dest: u32,
    },
    Element {
        lane: u32,
        index_bits: u32,
        insert: bool,
    },
    Shuffle {
        start: u32,
        count: u32,
    },
    Pointer {
        left: usize,
        right: usize,
        op: PointerOp,
    },
}

#[derive(Clone, Copy, Debug)]
enum Count {
    Ctz,
    Clz,
    Popcount,
}

#[derive(Clone, Copy, Debug)]
enum PointerOp {
    Compare(u32),
    Select,
    Phi,
}

#[derive(Clone, Copy, Debug, Default)]
struct Intrinsic<'n> {
    name: &'n str,
    count: usize,
    bits: u32,
    mask: u32,
    compared_fast_root: bool,
    opencl: bool,
}

// Compare the same fields formerly appended to the blob. Private storage
// contributes only the two identity comparisons, never a process address.
#[derive(Default, Debug, Eq, PartialEq)]
struct Metadata {
    error: Option<&'static CStr>,
    selected: Option<Selection>,
}

#[derive(Debug, Eq, PartialEq)]
struct Selection {
    kind: u32,
    resource: u32,
    candidates: u64,
    nullable: bool,
    same_left: bool,
    same_right: bool,
}

fn pointer_op<'a>(
    b: Builder<'a>,
    op: PointerOp,
    [left, right]: [lower::Address<'a>; 2],
    original: bool,
    metadata: &mut Metadata,
) -> Option<Def<'a>> {
    match op {
        PointerOp::Compare(predicate) => {
            let result = if original {
                pointer::compare(b, predicate, left, right)
            } else {
                lower::compare(b, predicate, left, right)
            };
            match result {
                Ok(value) => Some(value.def()),
                Err(error) => {
                    metadata.error = Some(error);
                    None
                }
            }
        }
        PointerOp::Select => {
            let cond = b.undef(1, 1).predicate();
            let selected = if original {
                pointer::select(b, cond, left, right)
            } else {
                lower::select(b, cond, left, right)
            };
            let root = match selected {
                Some(address) => {
                    if let Some(nn) = address.nonnull {
                        b.inot(nn);
                    }
                    if let Some(which) = address.which {
                        b.bit_not(which);
                    }
                    address.root
                }
                None => {
                    metadata.error = Some(c"incompatible buffers");
                    Pointer::default()
                }
            };
            metadata.selected = Some(Selection {
                kind: root.kind,
                resource: root.resource,
                candidates: root.candidates,
                nullable: root.nullable,
                same_left: root.private == left.root.private,
                same_right: root.private == right.root.private,
            });
            selected?.offset
        }
        PointerOp::Phi => {
            let offset = b.local(LocalType::Uint, 1, c"pphi");
            let nn = left
                .root
                .nullable
                .then(|| b.local(LocalType::Bool, 1, c"pphi_nn"));
            let slot =
                (left.root.candidates != 0).then(|| b.local(LocalType::Uint, 1, c"pphi_which"));
            let store = if original {
                pointer::store_phi
            } else {
                lower::store_phi
            };
            metadata.error = store(b, left.root, right, offset, slot, nn).err();
            None
        }
    }
}

fn emit<'a>(
    b: Builder<'a>,
    op: Operation<'_>,
    x: Def<'a>,
    y: Def<'a>,
    original: bool,
    metadata: &mut Metadata,
) -> Option<Def<'a>> {
    use Operation::*;
    match op {
        Shift if original => Some(reference::shift_count(b, x)),
        Shift => Some(air2nir::shift_count(b, x)),
        Count(kind) if original => Some(reference::count(b, x, kind)),
        Count(kind) => {
            let bit_op = match kind {
                self::Count::Ctz => BitOp::Ctz,
                self::Count::Clz => BitOp::Clz,
                self::Count::Popcount => BitOp::Popcount,
            };
            Some(air2nir::bit_op(b, x, bit_op))
        }
        Hyperbolic(kind) if original => Some(reference::hyperbolic(b, x, kind)),
        Hyperbolic(kind) => Some(air2nir::hyperbolic(b, x, kind)),
        Pack(name) if original => reference::pack(b, name, x),
        Pack(name) => air2nir::pack(b, name.as_bytes(), x),
        Fcmp(p) if original => reference::fcmp(b, p, x, y).map(Pred::def),
        Fcmp(p) => air2nir::fcmp(b, p, x, y).map(Pred::def),
        Icmp(p) if original => reference::icmp(b, p, x, y).map(Pred::def),
        Icmp(p) => air2nir::icmp(b, p, x, y).map(Pred::def),
        Convert(from, to, bits) if original => Some(reference::convert(b, x, from, to, bits)),
        Convert(from, to, bits) => Some(call::convert(b, x, from, to, bits)),
        Binary(opcode) if original => instruction::binary(b, opcode, x, y),
        Binary(opcode) => inst::binary(b, opcode, x, y),
        Unary(opcode, bits) if original => instruction::unary(b, opcode, x, bits),
        Unary(opcode, bits) => inst::unary(b, opcode, x, bits),
        Bitcast {
            count,
            bits,
            source,
            dest,
        } => {
            let cast = if original {
                instruction::bitcast
            } else {
                inst::bitcast
            };
            cast(b, x, count, bits, source, dest)
        }
        Element {
            lane,
            index_bits,
            insert,
        } => {
            let element = insert.then(|| b.undef(1, x.bits()));
            let index = (index_bits != 0).then(|| b.undef(1, index_bits));
            if original {
                Some(instruction::element(b, x, element, index, lane))
            } else {
                let index = index.map_or(inst::Index::Constant(lane), inst::Index::Dynamic);
                inst::element(b, x, element, index)
            }
        }
        Shuffle { start, count } => {
            let mut mask = [0; MAX_COMPONENTS];
            let mask = &mut mask[..count as usize];
            for (i, slot) in mask.iter_mut().enumerate() {
                let lane = (i as u32 + start) % (2 * x.components() + 1);
                *slot = if lane == 2 * x.components() {
                    -1
                } else {
                    lane as i32
                };
            }
            if original {
                Some(instruction::shuffle(b, x, y, mask))
            } else {
                inst::shuffle(b, x, y, mask, -1)
            }
        }
        Pointer { left, right, op } => {
            let addresses = [pointer::address(b, left, x), pointer::address(b, right, y)];
            pointer_op(b, op, addresses, original, metadata)
        }
        Intrinsic(mut probe) => {
            let mut args = [x, y, x, x];
            if probe.name.starts_with("llvm.is.fpclass.") {
                args[1] = b.imm_int(probe.mask as i32);
            }
            let args = &mut args[..probe.count];
            for arg in args.iter_mut().skip(2) {
                *arg = b.undef(x.components(), x.bits());
            }
            if probe.bits == 0 {
                probe.bits = x.bits();
            }
            if original {
                intrinsic::emit(b, probe, args)
            } else {
                let call = call::Call {
                    width: x.components(),
                    bits: probe.bits,
                    fpclass_mask: probe.mask,
                    compared_fast_root: probe.compared_fast_root,
                    opencl: probe.opencl,
                };
                call::emit(b, probe.name.as_bytes(), args, call)
            }
        }
    }
}

fn build<'s>(
    shader: &'s mut Shader,
    width: u32,
    bits: u32,
    op: Operation<'_>,
    preserve: bool,
    original: bool,
) -> (&'s [u8], Metadata) {
    let mut metadata = Metadata::default();
    let saved = shader.set_flags(preserve);
    let b = shader.builder();
    let x = b.undef(width, bits);
    let y = b.undef(width, bits);
    let result = emit(b, op, x, y, original, &mut metadata);
    assert_eq!(flags(b), saved, "{op:?} changed caller FP flags");
    if let Some(value) = result {
        // Include the return value in the graph, even for a no-op shift.
        b.bit_not(value);
    }
    let bytes = shader
        .serialize(Some(c"air_lower"))
        .unwrap_or_else(|| panic!("{op:?} failed to serialize"));
    (bytes, metadata)
}

// SAFETY: This archive supplies the sole entry point in the AIR lowering executable.
#[unsafe(export_name = "main")]
extern "C" fn run() -> i32 {
    with_glsl(compare)
}

fn compare() -> i32 {
    let mut count = 0;
    let mut failed = false;
    cases::visit(|width, bits, op| {
        if failed {
            return;
        }
        for preserve in [false, true] {
            let mut reference = Shader::fragment(c"air_lower", false);
            let expected = build(&mut reference, width, bits, op, preserve, true);
            let mut shader = Shader::fragment(c"air_lower", false);
            let actual = build(&mut shader, width, bits, op, preserve, false);
            if expected != actual {
                std::eprintln!(
                    "{op:?} {width}x{bits} preserve NaN/Inf {preserve} NIR mismatch ({} vs {} bytes, {:?} vs {:?})",
                    expected.0.len(),
                    actual.0.len(),
                    expected.1,
                    actual.1
                );
                failed = true;
                return;
            }
            count += 1;
        }
    });
    if failed {
        return 1;
    }
    std::println!("PASS {count} AIR lowering NIR comparisons");
    0
}
