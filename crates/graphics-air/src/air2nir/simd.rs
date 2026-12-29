//! Native V3D subgroups, four-lane quads and the operations shared with
//! emulated 32-lane tile groups.

mod tile;

pub(crate) use tile::tile_thread;

use super::analysis;
use crate::llvm::ir::Instruction;
use crate::nir::{
    Builder, Def, MAX_COMPONENTS, Pred,
    simd::{Barrier, Reduction, Tile},
};

// The comparison fixture uses mf_air_simd_status in air_lower.h.
#[cfg_attr(feature = "comparison", repr(u32))]
pub(crate) enum Status {
    Other,
    #[cfg(feature = "comparison")]
    Handled,
    Missing,
    Scratch,
    Divergent,
    Barrier,
    Unsupported,
}

pub(crate) struct Call<'a, 's> {
    pub b: Builder<'a>,
    pub inst: Instruction<'a>,
    pub args: &'s [Def<'a>],
    pub count: u32,
    pub int64: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Float,
    Signed,
    Unsigned,
}

impl Kind {
    // Suffixes include .v4f16, .s.i32, .u.i32 and .s.v4i16.
    fn parse(suffix: &[u8]) -> Self {
        if suffix.contains(&b'f') {
            Self::Float
        } else if suffix.windows(3).any(|s| s == b".s.") {
            Self::Signed
        } else {
            Self::Unsigned
        }
    }

    // A shuffle preserves the low bits, so integer lanes are zero extended.
    fn shuffle(self) -> Self {
        if self == Self::Float {
            self
        } else {
            Self::Unsigned
        }
    }

    // V3D's shuffle operates on 32-bit registers. Predicates stay one bit
    // except when published through threadgroup memory.
    fn widen<'a>(self, b: Builder<'a>, value: Def<'a>) -> Def<'a> {
        if matches!(value.bits(), 1 | 32) {
            return value;
        }
        match self {
            Self::Float => b.f2f32(value),
            Self::Signed => b.i2i32(value),
            Self::Unsigned => b.u2u32(value),
        }
    }

    fn narrow<'a>(self, b: Builder<'a>, value: Def<'a>, bits: u32) -> Def<'a> {
        if matches!(bits, 1 | 32) || value.bits() == bits {
            return value;
        }
        match self {
            Self::Float => b.f2f(value, bits),
            Self::Signed => b.i2i(value, bits),
            Self::Unsigned => b.u2u(value, bits),
        }
    }
}

#[derive(Clone, Copy)]
enum Scan {
    Reduce,
    Inclusive,
    Exclusive,
}

#[derive(Clone, Copy)]
enum Shuffle {
    Index,
    Xor,
    Down,
    Up,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Vote {
    Any,
    All,
    Ballot,
}

enum Operation {
    Vote(Vote),
    Reduce(Scan, Reduction),
    BroadcastFirst,
    Shuffle(Shuffle),
    Fill { down: bool },
}

impl Operation {
    fn parse(base: &[u8], quad: bool, count: u32, args: &[Def<'_>]) -> Option<(Self, Kind)> {
        if !quad {
            let vote = match base {
                b"any" => Some(Vote::Any),
                b"all" => Some(Vote::All),
                _ if base.starts_with(b"ballot.") => Some(Vote::Ballot),
                _ => None,
            };
            if let Some(vote) = vote {
                return Some((Self::Vote(vote), Kind::Unsigned));
            }
        }
        let dot = base.iter().position(|&c| c == b'.')?;
        let kind = Kind::parse(&base[dot..]);
        let name = &base[..dot];
        let action = match name {
            b"broadcast_first" if count == 1 => Self::BroadcastFirst,
            b"broadcast" | b"shuffle" if count == 2 => Self::Shuffle(Shuffle::Index),
            b"shuffle_xor" if count == 2 => Self::Shuffle(Shuffle::Xor),
            b"shuffle_down" if count == 2 => Self::Shuffle(Shuffle::Down),
            b"shuffle_up" if count == 2 => Self::Shuffle(Shuffle::Up),
            b"shuffle_and_fill_down" if !quad && count == 4 => Self::Fill { down: true },
            b"shuffle_and_fill_up" if !quad && count == 4 => Self::Fill { down: false },
            _ if count > 0 => {
                let (scan, name) = if quad {
                    (Scan::Reduce, name)
                } else if let Some(op) = name.strip_prefix(b"prefix_inclusive_") {
                    (Scan::Inclusive, op)
                } else if let Some(op) = name.strip_prefix(b"prefix_exclusive_") {
                    (Scan::Exclusive, op)
                } else {
                    (Scan::Reduce, name)
                };
                let op = match (name, kind) {
                    (b"sum", Kind::Float) => Reduction::Fadd,
                    (b"sum", _) => Reduction::Iadd,
                    (b"product", Kind::Float) => Reduction::Fmul,
                    (b"product", _) => Reduction::Imul,
                    (b"min", Kind::Float) => Reduction::Fmin,
                    (b"min", Kind::Signed) => Reduction::Imin,
                    (b"min", _) => Reduction::Umin,
                    (b"max", Kind::Float) => Reduction::Fmax,
                    (b"max", Kind::Signed) => Reduction::Imax,
                    (b"max", _) => Reduction::Umax,
                    (b"and", _) => Reduction::And,
                    (b"or", _) => Reduction::Or,
                    (b"xor", _) => Reduction::Xor,
                    _ => return None,
                };
                Self::Reduce(scan, op)
            }
            _ => return None,
        };
        // A malformed AIR suffix can label an i8 as floating point.
        // Mesa has no 8-bit float conversion. Predicates bypass conversion.
        let values = if matches!(action, Self::Fill { .. }) {
            2
        } else {
            1
        };
        if kind == Kind::Float
            && args
                .iter()
                .take(values)
                .any(|x| !matches!(x.bits(), 1 | 16 | 32 | 64))
        {
            return None;
        }
        Some((action, kind))
    }
}

// Explicit lane reads split vectors into scalars. Relative subgroup
// shuffles are scalarized by V3D later.
fn read<'a>(b: Builder<'a>, value: Def<'a>, kind: Kind, lane: Option<Def<'a>>) -> Def<'a> {
    let wide = kind.widen(b, value);
    let lane = lane.map(|x| b.u2u32(x));
    let read_one = |x| match lane {
        Some(index) => b.shuffle(x, index),
        None => b.read_first_invocation(x),
    };
    let width = wide.components() as usize;
    let result = if width == 1 {
        read_one(wide)
    } else {
        let mut components = [wide; MAX_COMPONENTS];
        for (i, x) in components[..width].iter_mut().enumerate() {
            *x = read_one(b.channel(wide, i as u32));
        }
        b.vector(&components[..width])
    };
    kind.narrow(b, result, value.bits())
}

// Metal divides the group into power-of-two segments. Read filling_data
// when the shift would cross the segment boundary.
fn fill_lanes<'a>(
    b: Builder<'a>,
    lane: Def<'a>,
    delta: Def<'a>,
    modulo: Def<'a>,
    down: bool,
) -> (Pred<'a>, Def<'a>, Def<'a>) {
    let mask = b.iadd_imm(modulo, -1);
    let local = b.bit_and(lane, mask);
    let base = b.isub(lane, local);
    let wrap = |x| b.iadd(base, b.bit_and(x, mask));
    if down {
        let shifted = b.iadd(local, delta);
        (
            b.uge(shifted, modulo),
            wrap(shifted),
            wrap(b.isub(shifted, modulo)),
        )
    } else {
        (
            b.ult(local, delta),
            wrap(b.isub(local, delta)),
            wrap(b.iadd(b.isub(local, delta), modulo)),
        )
    }
}

impl<'a> Call<'a, '_> {
    fn bits(&self) -> u32 {
        analysis::shape(self.inst.value().scalar(), self.int64)
            .filter(|shape| shape.supported())
            .map_or(32, |shape| shape.bits)
    }

    pub(crate) fn emit(
        &self,
        name: &[u8],
        tile: Option<Tile<'a, '_>>,
        has_subgroups: &mut bool,
    ) -> Result<Option<Def<'a>>, Status> {
        let b = self.b;
        if name.starts_with(b"air.simdgroup.barrier") {
            if let Some(tile) = tile {
                if !self.uniform(&tile) {
                    return Err(Status::Barrier);
                }
                b.barrier(Barrier::Workgroup);
            } else {
                // The 16 hardware lanes run in lockstep. A workgroup
                // execution barrier here could deadlock divergent groups.
                b.barrier(Barrier::Subgroup);
            }
            return Ok(None);
        }
        if name.starts_with(b"air.get_simdgroup_size.") {
            return Ok(Some(if tile.is_some() {
                b.imm_int_n(32, self.bits())
            } else {
                *has_subgroups = true;
                b.u2u(b.subgroup_size(), self.bits())
            }));
        }
        let (base, quad) = if let Some(base) = name.strip_prefix(b"air.simd_") {
            if let Some(mut tile) = tile {
                return self.emit_tile(base, &mut tile);
            }
            (base, false)
        } else if let Some(base) = name.strip_prefix(b"air.quad_") {
            // Aligned quads stay on the hardware even in tile functions.
            (base, true)
        } else {
            return Err(Status::Other);
        };
        *has_subgroups = true;
        if !quad && base == b"is_first" {
            return Ok(Some(b.elect().def()));
        }
        let (op, kind) =
            Operation::parse(base, quad, self.count, self.args).ok_or(Status::Other)?;
        let &value = self.args.first().ok_or(Status::Missing)?;
        let result = match op {
            Operation::Vote(Vote::Any) => b.vote_any(value).def(),
            Operation::Vote(Vote::All) => b.vote_all(value).def(),
            Operation::Vote(Vote::Ballot) => b.u2u(b.ballot(value), self.bits()),
            Operation::Reduce(scan, reduction) => {
                let wide = kind.widen(b, value);
                let reduced = match scan {
                    Scan::Reduce => b.reduce(wide, reduction, if quad { 4 } else { 0 }),
                    Scan::Inclusive => b.inclusive_scan(wide, reduction),
                    Scan::Exclusive => b.exclusive_scan(wide, reduction),
                };
                kind.narrow(b, reduced, value.bits())
            }
            Operation::BroadcastFirst => read(b, value, kind, None),
            Operation::Shuffle(shuffle) => {
                let arg = b.u2u32(self.args[1]);
                let kind = kind.shuffle();
                if quad {
                    let lane = b.subgroup_lane();
                    let base = b.iand_imm(lane, u64::from(!3u32));
                    let index = match shuffle {
                        Shuffle::Index => arg,
                        Shuffle::Xor => b.ixor(lane, arg),
                        Shuffle::Down => b.iadd(lane, arg),
                        Shuffle::Up => b.isub(lane, arg),
                    };
                    let target = b.ior(base, b.iand_imm(index, 3));
                    read(b, value, kind, Some(target))
                } else {
                    let wide = kind.widen(b, value);
                    let shifted = match shuffle {
                        Shuffle::Index => b.shuffle(wide, arg),
                        Shuffle::Xor => b.shuffle_xor(wide, arg),
                        Shuffle::Down => b.shuffle_down(wide, arg),
                        Shuffle::Up => b.shuffle_up(wide, arg),
                    };
                    kind.narrow(b, shifted, value.bits())
                }
            }
            Operation::Fill { down } => {
                let delta = b.u2u32(self.args[2]);
                let modulo = b.u2u32(self.args[3]);
                let lane = b.subgroup_lane();
                let modulo = b.umin(modulo, b.imm_int(16));
                let (use_fill, src, filling) = fill_lanes(b, lane, delta, modulo, down);
                let data = read(b, value, kind.shuffle(), Some(src));
                let fill = read(b, self.args[1], kind.shuffle(), Some(filling));
                b.bcsel(use_fill, fill, data)
            }
        };
        Ok(Some(result))
    }
}
