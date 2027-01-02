//! Subgroup lowering from graphics/compiler/air2nir.c at 58bfa93, with
//! the original floating-point width checks and two uses of the same inputs.
use super::{Builder, Def};
use crate::air2nir::simd::{Call, Status};
use crate::llvm::ir::{Instruction, fixture_shape, flow::Block};
use crate::nir::{
    Pred,
    fixture::Shader,
    simd::{Barrier, Blocks, Reduction, State, Tile},
};
use std::vec::Vec;

mod tile;

#[derive(PartialEq)]
struct Graph {
    statuses: Vec<u32>,
    subgroups: bool,
    scratch: u32,
    published: Vec<(u32, bool, [bool; 4])>,
    bytes: Vec<u8>,
}

struct Context<'a> {
    b: Builder<'a>,
    inst: Instruction<'a>,
    args: Vec<Def<'a>>,
    mapped: [Option<Block<'a>>; 4],
    uniform: u64,
    scratch: u32,
    published: Vec<(Def<'a>, u32, bool)>,
    subgroups: bool,
    int64: bool,
}

fn graph(inst: Instruction<'_>, mode: u32, reference: bool) -> Graph {
    let mut shader = Shader::simple(c"simd", false, false);
    let b = shader.builder();
    b.set_shared_size(35);
    let mut c = Context {
        b,
        inst,
        args: Vec::new(),
        mapped: [None; 4],
        uniform: if mode == 4 { u64::MAX } else { 0 },
        scratch: if mode == 5 { 44 * 1024 } else { 0 },
        published: Vec::new(),
        subgroups: false,
        int64: matches!(mode, 1 | 4),
    };
    let count = inst.argument_count();
    for (i, value) in inst.operands().take(count.min(4) as usize).enumerate() {
        let (ok, width, bits, _) = fixture_shape(value, c.int64);
        assert!(ok);
        let def = if let Some(j) = inst.operands().take(i).position(|v| v == value) {
            c.args[j]
        } else {
            b.input_undef(width, bits)
        };
        c.args.push(def);
        if mode != 3 {
            c.mapped[i] = value.instruction().and_then(Instruction::block);
        }
    }
    let mut state = State::fixture(c.uniform, c.scratch);
    let mut statuses = Vec::new();
    for _ in 0..2 {
        let result = if reference {
            c.reference(mode >= 2)
        } else {
            let tile = (mode >= 2).then_some(Tile {
                state: &mut state,
                blocks: Blocks::Fixture(b, c.mapped),
            });
            let call = Call {
                b,
                inst,
                args: &c.args,
                count,
                int64: c.int64,
            };
            let mut used = false;
            let result = call.emit(inst.callee_name(), tile, &mut used);
            c.subgroups |= used;
            result
        };
        match result {
            Err(status) => {
                statuses.push(status as u32);
                break;
            }
            Ok(value) => {
                statuses.push(1);
                if let Some(def) = value {
                    b.bit_not(def);
                }
            }
        }
    }
    let (scratch, published) = if reference {
        (
            c.scratch,
            c.published
                .iter()
                .map(|&(value, offset, float)| {
                    let aliases =
                        core::array::from_fn(|i| c.args.get(i).is_some_and(|arg| arg.same(value)));
                    (offset, float, aliases)
                })
                .collect(),
        )
    } else {
        (state.scratch_bytes(), state.fixture_publications(&c.args))
    };
    Graph {
        statuses,
        subgroups: c.subgroups,
        scratch,
        published,
        bytes: shader.serialize(None).expect("serialize SIMD").to_vec(),
    }
}

pub(crate) fn compare(inst: Instruction<'_>) -> usize {
    let name = inst.callee_name();
    if !name.starts_with(b"air.simd_")
        && !name.starts_with(b"air.quad_")
        && !name.starts_with(b"air.get_simdgroup_size.")
        && !name.starts_with(b"air.simdgroup.barrier")
    {
        return 0;
    }
    for mode in 0..6 {
        assert!(
            graph(inst, mode, true) == graph(inst, mode, false),
            "SIMD mismatch in mode {mode}, {}",
            inst.text()
        );
    }
    6
}

#[derive(Clone, Copy, Default)]
struct Flags {
    float: bool,
    signed: bool,
}

impl Flags {
    fn parse(base: &[u8]) -> Self {
        let Some(dot) = base.iter().position(|&b| b == b'.') else {
            return Self::default();
        };
        let suffix = &base[dot..];
        let float = suffix.contains(&b'f');
        Self {
            float,
            signed: !float && suffix.windows(3).any(|s| s == b".s."),
        }
    }

    fn valid(self, v: Def<'_>) -> bool {
        !self.float || matches!(v.bits(), 1 | 16 | 32 | 64)
    }

    fn widen<'a>(self, b: Builder<'a>, v: Def<'a>) -> Def<'a> {
        if matches!(v.bits(), 1 | 32) {
            v
        } else if self.float {
            b.f2f32(v)
        } else if self.signed {
            b.i2i32(v)
        } else {
            b.u2u32(v)
        }
    }

    fn narrow<'a>(self, b: Builder<'a>, v: Def<'a>, bits: u32) -> Def<'a> {
        if matches!(bits, 1 | 32) || v.bits() == bits {
            v
        } else if self.float {
            b.f2f(v, bits)
        } else if self.signed {
            b.i2i(v, bits)
        } else {
            b.u2u(v, bits)
        }
    }

    fn reduction(self, op: &[u8]) -> Option<Reduction> {
        use Reduction::*;
        Some(if op.starts_with(b"sum.") {
            if self.float { Fadd } else { Iadd }
        } else if op.starts_with(b"product.") {
            if self.float { Fmul } else { Imul }
        } else if op.starts_with(b"min.") {
            if self.float {
                Fmin
            } else if self.signed {
                Imin
            } else {
                Umin
            }
        } else if op.starts_with(b"max.") {
            if self.float {
                Fmax
            } else if self.signed {
                Imax
            } else {
                Umax
            }
        } else if op.starts_with(b"and.") {
            And
        } else if op.starts_with(b"or.") {
            Or
        } else if op.starts_with(b"xor.") {
            Xor
        } else {
            return None;
        })
    }
}

fn shuffle(base: &[u8]) -> bool {
    base.starts_with(b"broadcast.")
        || base.starts_with(b"shuffle.")
        || base.starts_with(b"shuffle_down.")
        || base.starts_with(b"shuffle_up.")
        || base.starts_with(b"shuffle_xor.")
}

fn fill(base: &[u8]) -> bool {
    base.starts_with(b"shuffle_and_fill_down.") || base.starts_with(b"shuffle_and_fill_up.")
}

// Compute both source lanes within a modulo-lane segment, preserving the
// two separate local-minus-delta operations in the upward case.
fn lanes<'a>(
    b: Builder<'a>,
    lane: Def<'a>,
    delta: Def<'a>,
    modulo: Def<'a>,
    down: bool,
) -> (Pred<'a>, Def<'a>, Def<'a>) {
    let mask = b.iadd_imm(modulo, -1);
    let local = b.bit_and(lane, mask);
    let segment = b.isub(lane, local);
    if down {
        let shifted = b.iadd(local, delta);
        let fill = b.uge(shifted, modulo);
        let src = b.iadd(segment, b.bit_and(shifted, mask));
        let other = b.iadd(segment, b.bit_and(b.isub(shifted, modulo), mask));
        (fill, src, other)
    } else {
        let fill = b.ult(local, delta);
        let src = b.iadd(segment, b.bit_and(b.isub(local, delta), mask));
        let other = b.iadd(
            segment,
            b.bit_and(b.iadd(b.isub(local, delta), modulo), mask),
        );
        (fill, src, other)
    }
}

fn channels<'a>(b: Builder<'a>, v: Def<'a>, emit: impl Fn(Def<'a>) -> Def<'a>) -> Def<'a> {
    if v.components() == 1 {
        return emit(v);
    }
    let components: Vec<_> = (0..v.components()).map(|i| emit(b.channel(v, i))).collect();
    b.vector(&components)
}

fn shuffle_value<'a>(b: Builder<'a>, v: Def<'a>, index: Def<'a>, float: bool) -> Def<'a> {
    let flags = Flags {
        float,
        signed: false,
    };
    let wide = flags.widen(b, v);
    let index = b.u2u32(index);
    let result = channels(b, wide, |x| b.shuffle(x, index));
    flags.narrow(b, result, v.bits())
}

type ResultValue<'a> = Result<Option<Def<'a>>, Status>;

impl<'a> Context<'a> {
    fn bits(&self) -> u32 {
        let (ok, _, bits, _) = fixture_shape(self.inst.value(), self.int64);
        if ok { bits } else { 32 }
    }

    fn reference(&mut self, tile: bool) -> ResultValue<'a> {
        let name = self.inst.callee_name();
        let b = self.b;
        if tile && !name.starts_with(b"air.quad_") {
            return self.tile(name);
        }
        if name.starts_with(b"air.simdgroup.barrier") {
            b.barrier(Barrier::Subgroup);
            return Ok(None);
        }
        if name.starts_with(b"air.get_simdgroup_size.") {
            self.subgroups = true;
            return Ok(Some(b.u2u(b.subgroup_size(), self.bits())));
        }
        self.subgroups = true;
        if name == b"air.simd_is_first" {
            return Ok(Some(b.elect().def()));
        }
        if matches!(name, b"air.simd_any" | b"air.simd_all")
            || name.starts_with(b"air.simd_ballot.")
        {
            let Some(&x) = self.args.first() else {
                assert_eq!(self.inst.argument_count(), 0);
                assert!(self.inst.first_operand_is_callee());
                return Err(Status::Missing);
            };
            return Ok(Some(match name {
                b"air.simd_any" => b.vote_any(x).def(),
                b"air.simd_all" => b.vote_all(x).def(),
                _ => b.u2u(b.ballot(x), self.bits()),
            }));
        }
        let quad = name.starts_with(b"air.quad_");
        let base = &name[9..];
        let count = self.inst.argument_count();
        let flags = Flags::parse(base);
        let exclusive = !quad && base.starts_with(b"prefix_exclusive_");
        let inclusive = !quad && base.starts_with(b"prefix_inclusive_");
        let tail = if exclusive || inclusive {
            &base[17..]
        } else {
            base
        };
        if let Some(op) = flags.reduction(tail) {
            if count == 0 || !flags.valid(self.args[0]) {
                return Err(Status::Other);
            }
            let val = self.args[0];
            let w = flags.widen(b, val);
            let res = if exclusive {
                b.exclusive_scan(w, op)
            } else if inclusive {
                b.inclusive_scan(w, op)
            } else {
                b.reduce(w, op, if quad { 4 } else { 0 })
            };
            return Ok(Some(flags.narrow(b, res, val.bits())));
        }
        if base.starts_with(b"broadcast_first.") && count == 1 {
            let val = self.args[0];
            if !flags.valid(val) {
                return Err(Status::Other);
            }
            let w = flags.widen(b, val);
            let res = channels(b, w, |x| b.read_first_invocation(x));
            return Ok(Some(flags.narrow(b, res, val.bits())));
        }
        if shuffle(base) && count == 2 {
            let val = self.args[0];
            if !flags.valid(val) {
                return Err(Status::Other);
            }
            let arg = b.u2u32(self.args[1]);
            if !quad {
                let unsigned = Flags {
                    signed: false,
                    ..flags
                };
                let w = unsigned.widen(b, val);
                let res = if base.starts_with(b"shuffle_xor.") {
                    b.shuffle_xor(w, arg)
                } else if base.starts_with(b"shuffle_down.") {
                    b.shuffle_down(w, arg)
                } else if base.starts_with(b"shuffle_up.") {
                    b.shuffle_up(w, arg)
                } else {
                    b.shuffle(w, arg)
                };
                return Ok(Some(unsigned.narrow(b, res, val.bits())));
            }
            let lane = b.subgroup_lane();
            let qbase = b.iand_imm(lane, u64::from(!3u32));
            let index = if base.starts_with(b"shuffle_xor.") {
                b.ixor(lane, arg)
            } else if base.starts_with(b"shuffle_down.") {
                b.iadd(lane, arg)
            } else if base.starts_with(b"shuffle_up.") {
                b.isub(lane, arg)
            } else {
                arg
            };
            let target = b.ior(qbase, b.iand_imm(index, 3));
            return Ok(Some(shuffle_value(b, val, target, flags.float)));
        }
        if !quad && fill(base) && count == 4 {
            let data = self.args[0];
            let fill = self.args[1];
            if !flags.valid(data) || !flags.valid(fill) {
                return Err(Status::Other);
            }
            let delta = b.u2u32(self.args[2]);
            let modulo = b.u2u32(self.args[3]);
            let lane = b.subgroup_lane();
            let modulo = b.umin(modulo, b.imm_int(16));
            let (choose, src, other) = lanes(
                b,
                lane,
                delta,
                modulo,
                base.starts_with(b"shuffle_and_fill_down."),
            );
            let from_data = shuffle_value(b, data, src, flags.float);
            let from_fill = shuffle_value(b, fill, other, flags.float);
            return Ok(Some(b.bcsel(choose, from_fill, from_data)));
        }
        Err(Status::Other)
    }
}
