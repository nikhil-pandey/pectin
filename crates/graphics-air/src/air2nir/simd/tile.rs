//! Tile functions have no threadExecutionWidth. QuartzCore's blur reads
//! a 32-pixel row per group and tile_average_luma expects eight sums per
//! 256 threads. Two 16-lane QPU threads exchange values through shared
//! memory, so every thread in the workgroup must reach each barrier.

use super::{
    Barrier, Builder, Call, Def, Kind, Operation, Reduction, Scan, Shuffle, Status, Tile, Vote,
    fill_lanes,
};
use crate::air2nir::flow::block_uniform;

const MAX_THREADS: u32 = 1024; // MFCS_MAX_COARSEN_WG
const MAX_SCRATCH: u32 = 48 * 1024;

// The local invocation index follows Metal's SIMD order. Each group of
// four lanes is a 2x2 quad, also a QPU quad. rv_tile_dispatch accepts
// only even tile dimensions up to 32 threads in each direction.
pub(crate) fn tile_thread(b: Builder<'_>) -> (Def<'_>, Def<'_>) {
    let local = b.local_index();
    let size = b.workgroup_size();
    let columns = b.ushr_imm(b.channel(size, 0), 1);
    let rows = b.ushr_imm(b.channel(size, 1), 1);
    let quad = b.ushr_imm(local, 2);
    let lane = b.iand_imm(local, 3);

    // Visit bands of eight quad columns from left to right. Within each
    // band take two rows at a time, in blocks four quad columns wide.
    let split = |offset, span| {
        let group = b.udiv(offset, span);
        (group, b.isub(offset, b.imul(group, span)))
    };
    let (band, in_band) = split(quad, b.ishl_imm(rows, 3));
    let band_width = b.umin(b.imm_int(8), b.isub(columns, b.ishl_imm(band, 3)));
    let (pair, in_pair) = split(in_band, b.ishl_imm(band_width, 1));
    let height = b.umin(b.imm_int(2), b.isub(rows, b.ishl_imm(pair, 1)));
    let (block, in_block) = split(in_pair, b.ishl_imm(height, 2));
    let width = b.umin(b.imm_int(4), b.isub(band_width, b.ishl_imm(block, 2)));

    // Each block visits its upper row before its lower row. Metal's
    // thread_index_in_threadgroup numbers quads in row-major order.
    let row = b.udiv(in_block, width);
    let first_column = b.iadd(b.ishl_imm(band, 3), b.ishl_imm(block, 2));
    let qx = b.iadd(first_column, b.isub(in_block, b.imul(row, width)));
    let qy = b.iadd(b.ishl_imm(pair, 1), row);
    let x = b.iadd(b.ishl_imm(qx, 1), b.iand_imm(lane, 1));
    let y = b.iadd(b.ishl_imm(qy, 1), b.ushr_imm(lane, 1));
    let position = b.vec3(x, y, b.imm_int(0));
    let quad_index = b.iadd(b.imul(qy, columns), qx);
    let index = b.iadd(b.ishl_imm(quad_index, 2), lane);
    (position, index)
}

fn address<'a>(b: Builder<'a>, slot: Def<'a>, width: u32, offset: u32) -> Def<'a> {
    b.iadd_imm(b.imul_imm(slot, i64::from(4 * width)), i64::from(offset))
}

fn load<'a>(b: Builder<'a>, offset: u32, width: u32, index: Def<'a>) -> Def<'a> {
    let base = b.iand_imm(b.local_index(), u64::from(!31u32));
    let slot = b.iadd(base, b.iand_imm(index, 31));
    b.load_shared(address(b, slot, width, offset), width, 32, 4)
}

fn identity<'a>(b: Builder<'a>, reduction: Reduction, width: u32) -> Def<'a> {
    let zero = b.imm_zero(width, 32);
    let value = match reduction {
        Reduction::Fmul => b.imm_float_n(1.0, 32),
        Reduction::Imul => b.imm_int(1),
        Reduction::Fmin => b.imm_float(f32::INFINITY),
        Reduction::Fmax => b.imm_float(f32::NEG_INFINITY),
        Reduction::Imin => b.imm_int(i32::MAX),
        Reduction::Imax => b.imm_int(i32::MIN),
        Reduction::Umin | Reduction::And => b.imm_int(-1),
        _ => return zero,
    };
    if width == 1 {
        value
    } else {
        b.replicate(value, width)
    }
}

fn reduce<'a>(
    b: Builder<'a>,
    offset: u32,
    width: u32,
    lane: Def<'a>,
    scan: Scan,
    op: Reduction,
) -> Def<'a> {
    // Preserve lane order, including for floating point.
    let read = |i| {
        let value = load(b, offset, width, b.imm_int(i));
        let take = match scan {
            Scan::Reduce => return value,
            Scan::Inclusive => b.uge_imm(lane, i as u64),
            Scan::Exclusive => b.ult(b.imm_int(i), lane),
        };
        b.bcsel(take, value, identity(b, op, width))
    };
    (1..32).fold(read(0), |acc, i| b.combine(op, acc, read(i)))
}

impl<'a> Call<'a, '_> {
    pub(super) fn uniform(&self, tile: &Tile<'a, '_>) -> bool {
        self.inst
            .block()
            .is_some_and(|block| block_uniform(block, tile.uniform_args()).0)
    }

    // Reuse slots only for definitions executed exactly once by every
    // thread. Loop-local writes need a second barrier after the last read.
    fn publish(
        &self,
        tile: &mut Tile<'a, '_>,
        index: usize,
        kind: Kind,
        trail: &mut bool,
    ) -> Result<u32, Status> {
        let b = self.b;
        let value = self.args[index];
        let float = kind == Kind::Float;
        if let Some(offset) = tile.lookup(value, float) {
            return Ok(offset);
        }
        let width = value.components();
        let bytes = MAX_THREADS * 4 * width;
        let scratch = tile.scratch();
        if *scratch + bytes > MAX_SCRATCH {
            return Err(Status::Scratch);
        }
        *scratch += bytes;
        let offset = b.shared_size().wrapping_add(15) & !15;
        b.set_shared_size(offset.wrapping_add(bytes));

        let operand = self.inst.operands().nth(index).ok_or(Status::Missing)?;
        let hoist = if let Some(inst) = operand.instruction() {
            inst.block().is_some_and(|block| {
                tile.same_block(block, value)
                    && block_uniform(block, tile.uniform_args()) == (true, false)
            })
        } else {
            b.in_entry(value)
        };
        let store = || {
            let wide = if value.bits() == 1 {
                b.b2i32(value.predicate())
            } else {
                kind.widen(b, value)
            };
            b.store_shared(wide, address(b, b.local_index(), width, offset), 4);
            b.barrier(Barrier::Shared);
        };
        if hoist {
            b.after_def(value, store);
            tile.remember(value, offset, float);
        } else {
            if !self.uniform(tile) {
                return Err(Status::Divergent);
            }
            *trail = true;
            store();
        }
        Ok(offset)
    }

    fn vote(&self, offset: u32, vote: Vote) -> Def<'a> {
        let b = self.b;
        let mut acc = b.imm_int(i32::from(vote == Vote::All));
        for i in 0..32 {
            let x = b.ine_imm(load(b, offset, 1, b.imm_int(i)), 0);
            acc = match vote {
                Vote::Ballot => b.ior(acc, b.bcsel(x, b.imm_int(1 << i), b.imm_int(0))),
                Vote::All => b.bit_and(acc, b.b2i32(x)),
                Vote::Any => b.ior(acc, b.b2i32(x)),
            };
        }
        if vote == Vote::Ballot {
            b.u2u(acc, self.bits())
        } else {
            b.ine_imm(acc, 0).def()
        }
    }

    pub(super) fn emit_tile(
        &self,
        base: &[u8],
        tile: &mut Tile<'a, '_>,
    ) -> Result<Option<Def<'a>>, Status> {
        let b = self.b;
        let lane = b.iand_imm(b.local_index(), 31);
        if base == b"is_first" {
            return Ok(Some(b.ieq_imm(lane, 0).def()));
        }
        let Some(&value) = self.args.first() else {
            return Ok(None);
        };
        let (op, kind) =
            Operation::parse(base, false, self.count, self.args).ok_or(Status::Unsupported)?;
        let width = value.components();
        let narrow = |x| {
            if value.bits() == 1 {
                b.ine_imm(x, 0).def()
            } else {
                kind.narrow(b, x, value.bits())
            }
        };
        let mut trail = false;
        let mut publish = |index| self.publish(tile, index, kind, &mut trail);
        let result = match op {
            Operation::Vote(vote) => self.vote(publish(0)?, vote),
            Operation::Reduce(scan, op) => narrow(reduce(b, publish(0)?, width, lane, scan, op)),
            Operation::BroadcastFirst => narrow(load(b, publish(0)?, width, b.imm_int(0))),
            Operation::Shuffle(shuffle) => {
                let arg = b.u2u32(self.args[1]);
                let offset = publish(0)?;
                let (target, keep) = match shuffle {
                    Shuffle::Index => (arg, None),
                    Shuffle::Xor => (b.ixor(lane, arg), None),
                    Shuffle::Down => {
                        let t = b.iadd(lane, arg);
                        (t, Some(b.uge_imm(t, 32)))
                    }
                    Shuffle::Up => {
                        let keep = b.ult(lane, arg);
                        (b.isub(lane, arg), Some(keep))
                    }
                };
                let shifted = narrow(load(b, offset, width, target));
                // At either end, relative shifts keep the original value.
                keep.map_or(shifted, |p| b.bcsel(p, value, shifted))
            }
            Operation::Fill { down } => {
                let delta = b.u2u32(self.args[2]);
                let modulo = b.u2u32(self.args[3]);
                let offset = publish(0)?;
                let fill_offset = publish(1)?;
                let modulo = b.umin(b.umax(modulo, b.imm_int(1)), b.imm_int(32));
                let (use_fill, src, filling) = fill_lanes(b, lane, delta, modulo, down);
                let data = load(b, offset, width, src);
                let fill = load(b, fill_offset, width, filling);
                narrow(b.bcsel(use_fill, fill, data))
            }
        };
        if trail {
            b.barrier(Barrier::Shared);
        }
        Ok(Some(result))
    }
}
