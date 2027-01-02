//! Reference for 32-lane tile groups. Publish lanes at their definitions
//! when every thread passes exactly once. Otherwise use a trailing barrier.
use super::{
    Barrier, Builder, Context, Def, Flags, Reduction, ResultValue, Status, fill, lanes, shuffle,
};
use crate::air2nir::flow;

impl Flags {
    fn tile_narrow<'a>(self, b: Builder<'a>, v: Def<'a>, bits: u32) -> Def<'a> {
        if bits == 1 {
            b.ine_imm(v, 0).def()
        } else {
            self.narrow(b, v, bits)
        }
    }
}

fn lane_value<'a>(b: Builder<'a>, offset: u32, n: u32, index: Def<'a>) -> Def<'a> {
    let base = b.iand_imm(b.local_index(), u64::from(!31u32));
    let slot = b.iadd(base, b.iand_imm(index, 31));
    let address = b.iadd_imm(b.imul_imm(slot, i64::from(4 * n)), i64::from(offset));
    b.load_shared(address, n, 32, 4)
}

fn identity(b: Builder<'_>, op: Reduction, n: u32) -> Def<'_> {
    use Reduction::*;
    // Even a nonzero identity starts by emitting a zero in the original graph.
    let zero = b.imm_zero(n, 32);
    let value = match op {
        Fmul => b.imm_float_n(1.0, 32),
        Imul => b.imm_int(1),
        Fmin => b.imm_float(f32::INFINITY),
        Fmax => b.imm_float(f32::NEG_INFINITY),
        Imin => b.imm_int(i32::MAX),
        Imax => b.imm_int(i32::MIN),
        Umin | And => b.imm_int(-1),
        _ => zero,
    };
    if value.components() != n {
        b.replicate(value, n)
    } else {
        value
    }
}

impl<'a> Context<'a> {
    fn uniform(&self) -> bool {
        flow::block_uniform(self.inst.block().unwrap(), self.uniform).0
    }

    fn publish(&mut self, index: usize, flags: Flags) -> Result<(u32, bool), Status> {
        let b = self.b;
        let v = self.args[index];
        for &(value, offset, float) in &self.published {
            if value.same(v) && float == flags.float {
                return Ok((offset, false));
            }
        }
        let n = v.components();
        let offset = (b.shared_size() + 15) & !15;
        let bytes = 1024 * 4 * n;
        if self.scratch + bytes > 48 * 1024 {
            return Err(Status::Scratch);
        }
        self.scratch += bytes;
        b.set_shared_size(offset + bytes);
        let value = self.inst.operands().nth(index).unwrap();
        let hoist = if let Some(definition) = value.instruction() {
            let block = definition.block().unwrap();
            self.mapped.contains(&Some(block))
                && b.in_entry(v)
                && flow::block_uniform(block, self.uniform) == (true, false)
        } else {
            b.in_entry(v)
        };
        let store = || {
            let widened = if v.bits() == 1 {
                b.b2i32(v.predicate())
            } else {
                flags.widen(b, v)
            };
            let address = b.iadd_imm(
                b.imul_imm(b.local_index(), i64::from(4 * n)),
                i64::from(offset),
            );
            b.store_shared(widened, address, 4);
            b.barrier(Barrier::Shared);
        };
        if hoist {
            b.after_def(v, store);
            if self.published.len() < 16 {
                self.published.push((v, offset, flags.float));
            }
        } else {
            if !self.uniform() {
                return Err(Status::Divergent);
            }
            store();
        }
        Ok((offset, !hoist))
    }

    pub(super) fn tile(&mut self, name: &[u8]) -> ResultValue<'a> {
        let b = self.b;
        if name.starts_with(b"air.get_simdgroup_size.") {
            return Ok(Some(b.imm_int_n(32, self.bits())));
        }
        if name.starts_with(b"air.simdgroup.barrier") {
            if !self.uniform() {
                return Err(Status::Barrier);
            }
            b.barrier(Barrier::Workgroup);
            return Ok(None);
        }
        let Some(base) = name.strip_prefix(b"air.simd_") else {
            return Err(Status::Other);
        };
        let lane = b.iand_imm(b.local_index(), 31);
        if name == b"air.simd_is_first" {
            return Ok(Some(b.ieq_imm(lane, 0).def()));
        }
        let Some(&v) = self.args.first() else {
            return Ok(None);
        };
        let n = v.components();
        let bits = v.bits();
        let flags = Flags::parse(base);
        let all = name == b"air.simd_all";
        let ballot = name.starts_with(b"air.simd_ballot.");
        let count = self.inst.argument_count();
        let (result, trail) = if all || name == b"air.simd_any" || ballot {
            let (offset, trail) = self.publish(0, Flags::default())?;
            let mut acc = b.imm_int(i32::from(all));
            for j in 0..32 {
                let x = b.ine_imm(lane_value(b, offset, 1, b.imm_int(j)), 0);
                acc = if ballot {
                    b.ior(acc, b.bcsel(x, b.imm_int((1u32 << j) as i32), b.imm_int(0)))
                } else if all {
                    b.bit_and(acc, b.b2i32(x))
                } else {
                    b.ior(acc, b.b2i32(x))
                };
            }
            let res = if ballot {
                b.u2u(acc, self.bits())
            } else {
                b.ine_imm(acc, 0).def()
            };
            (res, trail)
        } else {
            if !flags.valid(v) {
                return Err(Status::Unsupported);
            }
            let inclusive = base.starts_with(b"prefix_inclusive_");
            let exclusive = base.starts_with(b"prefix_exclusive_");
            let reduction = if inclusive || exclusive {
                &base[17..]
            } else {
                base
            };
            if let Some(op) = flags.reduction(reduction) {
                let (offset, trail) = self.publish(0, flags)?;
                let mut acc = None;
                for j in 0..32 {
                    let mut x = lane_value(b, offset, n, b.imm_int(j));
                    if inclusive || exclusive {
                        let take = if inclusive {
                            b.uge_imm(lane, j as u64)
                        } else {
                            b.ult(b.imm_int(j), lane)
                        };
                        x = b.bcsel(take, x, identity(b, op, n));
                    }
                    acc = Some(if let Some(previous) = acc {
                        b.combine(op, previous, x)
                    } else {
                        x
                    });
                }
                (flags.tile_narrow(b, acc.unwrap(), bits), trail)
            } else if base.starts_with(b"broadcast_first.") && count == 1 {
                let (offset, trail) = self.publish(0, flags)?;
                let first = lane_value(b, offset, n, b.imm_int(0));
                (flags.tile_narrow(b, first, bits), trail)
            } else if shuffle(base) && count == 2 {
                let arg = b.u2u32(self.args[1]);
                let (offset, trail) = self.publish(0, flags)?;
                let (target, keep) = if base.starts_with(b"shuffle_xor.") {
                    (b.ixor(lane, arg), None)
                } else if base.starts_with(b"shuffle_down.") {
                    let t = b.iadd(lane, arg);
                    (t, Some(b.uge_imm(t, 32)))
                } else if base.starts_with(b"shuffle_up.") {
                    let keep = b.ult(lane, arg);
                    (b.isub(lane, arg), Some(keep))
                } else {
                    (arg, None)
                };
                let result = flags.tile_narrow(b, lane_value(b, offset, n, target), bits);
                (keep.map_or(result, |keep| b.bcsel(keep, v, result)), trail)
            } else if fill(base) && count == 4 {
                if !flags.valid(self.args[1]) {
                    return Err(Status::Unsupported);
                }
                let delta = b.u2u32(self.args[2]);
                let modulo = b.u2u32(self.args[3]);
                let (offset, trail) = self.publish(0, flags)?;
                let (fill_offset, fill_trail) = self.publish(1, flags)?;
                let modulo = b.umin(b.umax(modulo, b.imm_int(1)), b.imm_int(32));
                let (choose, src, other) = lanes(
                    b,
                    lane,
                    delta,
                    modulo,
                    base.starts_with(b"shuffle_and_fill_down."),
                );
                let data = lane_value(b, offset, n, src);
                let fill = lane_value(b, fill_offset, n, other);
                (
                    flags.tile_narrow(b, b.bcsel(choose, fill, data), bits),
                    trail || fill_trail,
                )
            } else {
                return Err(Status::Unsupported);
            }
        };
        if trail {
            b.barrier(Barrier::Shared)
        }
        Ok(Some(result))
    }
}
