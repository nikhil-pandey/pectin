//! Metal compute argument values in hardware and tile SIMD order.

use super::analysis;
use crate::llvm::ir::Type;
use crate::nir::{Builder, Def};

// A tile shader computes its local coordinates once and reuses both
// definitions for all thread and quad arguments in the same entry block.
#[derive(Default)]
pub(crate) struct TileCoordinates<'a>(Option<(Def<'a>, Def<'a>)>);

impl<'a> TileCoordinates<'a> {
    fn coordinates(&mut self, b: Builder<'a>) -> (Def<'a>, Def<'a>) {
        *self.0.get_or_insert_with(|| super::simd::tile_thread(b))
    }
}

pub(crate) fn cast_sysval<'a>(
    b: Builder<'a>,
    mut value: Def<'a>,
    ty: Type,
    int64: bool,
) -> Def<'a> {
    let Some(shape) = analysis::shape(ty.scalar, int64).filter(|s| s.supported()) else {
        return value;
    };
    if ty.components < value.components() {
        value = b.trim_vector(value, ty.components);
    }
    if shape.bits != value.bits() {
        value = b.u2u(value, shape.bits);
    }
    value
}

// dispatchThreads: can end in a partial group. Metal and OpenCL both
// read the exact grid dimensions from the dispatch parameter buffer.
pub(super) fn grid_size(b: Builder<'_>) -> Def<'_> {
    const PARAMS: i32 = 31;
    const GRID_OFFSET: i32 = 0;
    b.load_ubo32(3, b.imm_int(PARAMS), b.imm_int(GRID_OFFSET), 16)
}

pub(crate) fn thread_value<'a>(
    b: Builder<'a>,
    kind: &[u8],
    tile: Option<&mut TileCoordinates<'a>>,
) -> Option<Def<'a>> {
    Some(match (kind, tile) {
        (b"air.threadgroup_position_in_grid", _) => b.workgroup_id(),
        (b"air.threads_per_threadgroup", _) => b.workgroup_size(),
        (b"air.threadgroups_per_grid", _) => b.num_workgroups(),
        (b"air.threads_per_grid", _) => grid_size(b),

        // Tile positions and linear indices preserve Metal's 2x2 quad order.
        (b"air.thread_position_in_grid", Some(tile)) => {
            let (position, _) = tile.coordinates(b);
            b.iadd(b.imul(b.workgroup_id(), b.workgroup_size()), position)
        }
        (b"air.thread_position_in_threadgroup", Some(tile)) => tile.coordinates(b).0,
        (b"air.thread_index_in_threadgroup", Some(tile)) => tile.coordinates(b).1,
        (b"air.quadgroup_index_in_threadgroup", Some(tile)) => b.ushr_imm(tile.coordinates(b).1, 2),

        // In tile SIMD-group g, lane l is local invocation 32g + l.
        // Preserve the original index load even for the two size queries.
        (b"air.simdgroup_index_in_threadgroup", Some(_)) => b.ushr_imm(b.local_index(), 5),
        (b"air.simdgroups_per_threadgroup", Some(_)) => {
            b.local_index();
            let size = b.workgroup_size();
            let area = b.imul(b.channel(size, 0), b.channel(size, 1));
            let threads = b.imul(area, b.channel(size, 2));
            b.ushr_imm(b.iadd_imm(threads, 31), 5)
        }
        (b"air.thread_index_in_simdgroup", Some(_)) => b.iand_imm(b.local_index(), 31),
        (b"air.threads_per_simdgroup", Some(_)) => {
            b.local_index();
            b.imm_int(32)
        }
        (b"air.thread_index_in_quadgroup", Some(_)) => b.iand_imm(b.local_index(), 3),

        (b"air.thread_position_in_grid", None) => b.global_invocation_id(),
        (b"air.thread_position_in_threadgroup", None) => b.local_invocation_id(),
        (b"air.thread_index_in_threadgroup", None) => b.local_index(),
        (b"air.simdgroup_index_in_threadgroup", None) => b.subgroup_id(),
        (b"air.simdgroups_per_threadgroup", None) => b.num_subgroups(),
        (b"air.thread_index_in_simdgroup", None) => b.subgroup_lane(),
        (b"air.thread_index_in_quadgroup", None) => b.iand_imm(b.subgroup_lane(), 3),
        (b"air.quadgroup_index_in_threadgroup", None) => {
            let lane = b.iadd(
                b.imul(b.subgroup_id(), b.subgroup_size()),
                b.subgroup_lane(),
            );
            b.ushr_imm(lane, 2)
        }
        (b"air.threads_per_simdgroup", None) => b.subgroup_size(),
        _ => return None,
    })
}
