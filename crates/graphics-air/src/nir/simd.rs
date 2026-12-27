//! Subgroup builders and the tile publication cache shared with air2nir.c.

use super::{Builder, Def, Pred};
use crate::air2nir::compute;
use crate::air2nir::simd::{self, Status};
use crate::llvm::{Value, ir::flow::Block};
use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of, size_of};
use core::ptr::null_mut;
use core::slice;

// Indices into reduction_ops in air_math_abi.c, independent of Mesa's
// generated opcode numbering.
#[derive(Clone, Copy)]
#[repr(u32)]
pub(crate) enum Reduction {
    Fadd,
    Iadd,
    Fmul,
    Imul,
    Fmin,
    Imin,
    Umin,
    Fmax,
    Imax,
    Umax,
    And,
    Or,
    Xor,
}

builders! {
    "pectin_nir_math_";
    subgroup_id() -> Def;
    num_subgroups() -> Def;
    subgroup_size() -> Def;
    subgroup_lane() -> Def;
    local_index() -> Def;
    elect() -> Pred;
    vote_any(x: Def<'a>) -> Pred;
    vote_all(x: Def<'a>) -> Pred;
    ballot(x: Def<'a>) -> Def;
    read_first_invocation(x: Def<'a>) -> Def;
    shuffle(x: Def<'a>, lane: Def<'a>) -> Def;
    shuffle_xor(x: Def<'a>, mask: Def<'a>) -> Def;
    shuffle_down(x: Def<'a>, delta: Def<'a>) -> Def;
    shuffle_up(x: Def<'a>, delta: Def<'a>) -> Def;
    reduce(x: Def<'a>, op: Reduction, cluster: u32) -> Def;
    inclusive_scan(x: Def<'a>, op: Reduction) -> Def;
    exclusive_scan(x: Def<'a>, op: Reduction) -> Def;
    combine(op: Reduction, left: Def<'a>, right: Def<'a>) -> Def;
    replicate(x: Def<'a>, width: u32) -> Def if x.components() == 1 && matches!(width, 1..=5 | 8 | 16);
    load_shared(width: u32, address: Def<'a>) -> Def if matches!(width, 1..=5 | 8 | 16);
}

pub(crate) enum Barrier {
    Subgroup,
    Workgroup,
    Shared,
}

// The C adapter checks the size and alignment against nir_cursor. Only
// Mesa reads this storage, including its opaque instruction or block union.
type Cursor = MaybeUninit<[u64; 2]>;

// SAFETY: The inline Mesa adapters in air_math_abi.c borrow only this
// shader and the caller's cursor storage. None retains a Rust pointer.
unsafe extern "C" {
    fn pectin_nir_barrier(b: Builder<'_>, workgroup: bool, ssbo: bool);
    fn pectin_nir_store_shared<'a>(b: Builder<'a>, x: Def<'a>, address: Def<'a>);
    fn pectin_nir_shared_size(b: Builder<'_>) -> u32;
    fn pectin_nir_set_shared_size(b: Builder<'_>, size: u32);
    fn pectin_nir_in_entry<'a>(b: Builder<'a>, x: Def<'a>) -> bool;
    fn pectin_nir_after_def<'a>(b: Builder<'a>, x: Def<'a>, saved: *mut Cursor);
    fn pectin_nir_restore_cursor(b: Builder<'_>, saved: *const Cursor);
}

impl<'a> Builder<'a> {
    pub(crate) fn barrier(self, scope: Barrier) {
        // SAFETY: The builder is live. All three barriers order shared
        // memory, and the explicit AIR barriers also order device buffers.
        unsafe {
            pectin_nir_barrier(
                self,
                !matches!(scope, Barrier::Subgroup),
                !matches!(scope, Barrier::Shared),
            )
        }
    }

    pub(crate) fn store_shared(self, value: Def<'a>, address: Def<'a>) {
        // SAFETY: Both definitions belong to this shader. Mesa derives
        // the write mask from the live vector's component count.
        unsafe { pectin_nir_store_shared(self, value, address) }
    }

    pub(crate) fn shared_size(self) -> u32 {
        // SAFETY: The builder owns the shader's mutable info record.
        unsafe { pectin_nir_shared_size(self) }
    }

    pub(crate) fn set_shared_size(self, size: u32) {
        // SAFETY: As above. This sets only a byte count, not a host allocation.
        unsafe { pectin_nir_set_shared_size(self, size) }
    }

    pub(crate) fn in_entry(self, value: Def<'a>) -> bool {
        // SAFETY: The definition belongs to this live function.
        unsafe { pectin_nir_in_entry(self, value) }
    }

    pub(crate) fn after_def(self, value: Def<'a>, emit: impl FnOnce()) {
        let mut saved = Cursor::uninit();
        // SAFETY: The value belongs to this shader. Mesa initializes the
        // aligned cursor storage before switching to the definition's block.
        unsafe { pectin_nir_after_def(self, value, &mut saved) };
        emit();
        // SAFETY: Emission only inserts instructions. The saved position
        // still belongs to this function and the cursor is unchanged.
        unsafe { pectin_nir_restore_cursor(self, &saved) };
    }
}

#[repr(C)]
pub(crate) struct TileCoordinates<'a> {
    position: Def<'a>,
    index: Def<'a>,
}

impl<'a> TileCoordinates<'a> {
    pub(crate) fn coordinates(&mut self, b: Builder<'a>) -> (Def<'a>, Def<'a>) {
        if self.position.0.is_null() {
            (self.position, self.index) = simd::tile_thread(b);
        }
        (self.position, self.index)
    }
}

/// # Safety
/// Supply an exclusive builder and a live LLVM metadata string. For
/// tile shaders, supply an exclusive cache initialized to zero and used
/// only by this shader. Definitions remain owned by the shader.
// SAFETY: Sole definition of mf_air_thread_value in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_thread_value<'a>(
    b: Builder<'a>,
    kind: Value<'_>,
    tile: *mut TileCoordinates<'a>,
) -> *mut c_void {
    let Some(kind) = kind.string() else {
        return null_mut();
    };
    // SAFETY: Only tile shaders supply a live, exclusively borrowed cache.
    let tile = unsafe { tile.as_mut() };
    compute::thread_value(b, kind, tile).map_or(null_mut(), |v| v.0)
}

/// # Safety
/// Supply an exclusive builder, a live system value in its shader and
/// the corresponding LLVM argument from the borrowed module.
// SAFETY: Sole definition of mf_air_cast_sysval in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_cast_sysval<'a>(
    b: Builder<'a>,
    value: Def<'a>,
    arg: Value<'_>,
    int64: bool,
) -> Def<'a> {
    arg.value_type()
        .map_or(value, |ty| compute::cast_sysval(b, value, ty, int64))
}

#[repr(C)]
struct Publication {
    def: *mut c_void,
    offset: u32,
    is_float: bool,
}

#[repr(C)]
pub(super) struct State {
    uniform_args: u64,
    scratch: u32,
    count: u32,
    published: [Publication; 16],
}

#[repr(C)]
struct Output {
    value: *mut c_void,
    status: Status,
    has_subgroups: bool,
}

const _: () = {
    assert!(size_of::<TileCoordinates>() == 16 && align_of::<TileCoordinates>() == 8);
    assert!(offset_of!(TileCoordinates, index) == 8);
    assert!(size_of::<Publication>() == 16 && align_of::<Publication>() == 8);
    assert!(offset_of!(Publication, offset) == 8 && offset_of!(Publication, is_float) == 12);
    assert!(size_of::<State>() == 272 && align_of::<State>() == 8);
    assert!(offset_of!(State, scratch) == 8 && offset_of!(State, count) == 12);
    assert!(offset_of!(State, published) == 16);
    assert!(size_of::<Output>() == 16 && align_of::<Output>() == 8);
    assert!(offset_of!(Output, status) == 8 && offset_of!(Output, has_subgroups) == 12);
};

pub(super) type SameBlock<'a> = unsafe extern "C" fn(*mut c_void, Block<'a>, Def<'a>) -> bool;

pub(crate) struct Tile<'a, 's> {
    pub(super) state: &'s mut State,
    pub(super) blocks: *mut c_void,
    pub(super) same_block: SameBlock<'a>,
}

impl<'a> Tile<'a, '_> {
    pub(crate) fn uniform_args(&self) -> u64 {
        self.state.uniform_args
    }

    pub(crate) fn scratch(&mut self) -> &mut u32 {
        &mut self.state.scratch
    }

    pub(crate) fn lookup(&self, value: Def<'a>, is_float: bool) -> Option<u32> {
        self.state
            .published
            .iter()
            .take(self.state.count as usize)
            .find(|p| p.def == value.0 && p.is_float == is_float)
            .map(|p| p.offset)
    }

    pub(crate) fn remember(&mut self, value: Def<'a>, offset: u32, is_float: bool) {
        if let Some(slot) = self.state.published.get_mut(self.state.count as usize) {
            *slot = Publication {
                def: value.0,
                offset,
                is_float,
            };
            self.state.count += 1;
        }
    }

    pub(crate) fn same_block(&self, block: Block<'a>, value: Def<'a>) -> bool {
        // SAFETY: The map, LLVM block and NIR definition all belong to
        // this translation. The callback only reads the map.
        unsafe { (self.same_block)(self.blocks, block, value) }
    }
}

/// # Safety
/// Supply a live LLVM call and immutable module, its normalized C name,
/// an exclusive builder and the first min(count, 4) definition slots in
/// that shader. A non-null tile state must be zero-initialized at shader
/// creation and exclusively borrowed here. Its block map and synchronous
/// lookup must belong to the same translation.
// SAFETY: Sole definition of mf_air_simd_call in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_simd_call<'a>(
    b: Builder<'a>,
    value: Value<'a>,
    name: *const c_char,
    args: *const Def<'a>,
    count: u32,
    int64: bool,
    tile: *mut State,
    blocks: *mut c_void,
    same_block: SameBlock<'a>,
) -> Output {
    let mut output = Output {
        value: null_mut(),
        status: Status::Other,
        has_subgroups: false,
    };
    // SAFETY: The caller keeps the normalized name and four aligned
    // argument slots alive throughout this call, including for count zero.
    let name = unsafe { CStr::from_ptr(name) }.to_bytes();
    // SAFETY: The indicated prefix of the caller's array is initialized.
    let args = unsafe { slice::from_raw_parts(args, count.min(4) as usize) };
    if args.iter().any(|d| d.0.is_null()) {
        return output;
    }
    let Some(inst) = value.instruction() else {
        return output;
    };
    // SAFETY: Only the tile path supplies its exclusive, initialized state.
    let tile = unsafe { tile.as_mut() }.map(|state| Tile {
        state,
        blocks,
        same_block,
    });
    let call = simd::Call {
        b,
        inst,
        args,
        count,
        int64,
    };
    output.status = match call.emit(name, tile, &mut output.has_subgroups) {
        Ok(result) => {
            output.value = result.map_or(null_mut(), |d| d.0);
            Status::Handled
        }
        Err(status) => status,
    };
    output
}
