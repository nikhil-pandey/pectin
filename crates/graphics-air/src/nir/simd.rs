//! Subgroup builders and the tile publication cache used during call emission.

use super::{Builder, Def, Pred};
use crate::llvm::ir::flow::Block;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of, size_of};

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

#[derive(Default)]
#[repr(C)]
struct Publication {
    def: *mut c_void,
    offset: u32,
    is_float: bool,
}

#[derive(Default)]
#[repr(C)]
pub(super) struct State {
    uniform_args: u64,
    scratch: u32,
    count: u32,
    published: [Publication; 16],
}

impl State {
    pub(super) fn new(uniform_args: u64) -> Self {
        Self {
            uniform_args,
            ..Self::default()
        }
    }
}

const _: () = {
    assert!(size_of::<Publication>() == 16 && align_of::<Publication>() == 8);
    assert!(offset_of!(Publication, offset) == 8 && offset_of!(Publication, is_float) == 12);
    assert!(size_of::<State>() == 272 && align_of::<State>() == 8);
    assert!(offset_of!(State, scratch) == 8 && offset_of!(State, count) == 12);
    assert!(offset_of!(State, published) == 16);
};

pub(super) type SameBlock<'a> = unsafe extern "C" fn(*mut c_void, Block<'a>, Def<'a>) -> bool;

pub(super) enum Blocks<'a> {
    Native(*mut c_void, SameBlock<'a>),
    #[cfg(native_reflection_test)]
    Fixture(Builder<'a>, [Option<Block<'a>>; 4]),
}

pub(crate) struct Tile<'a, 's> {
    pub(super) state: &'s mut State,
    pub(super) blocks: Blocks<'a>,
}

#[cfg(native_reflection_test)]
impl State {
    pub(super) fn fixture(uniform_args: u64, scratch: u32) -> Self {
        Self {
            uniform_args,
            scratch,
            ..Self::default()
        }
    }

    pub(super) fn fixture_publications(
        &self,
        args: &[Def<'_>],
    ) -> std::vec::Vec<(u32, bool, [bool; 4])> {
        self.published[..self.count as usize]
            .iter()
            .map(|p| {
                let aliases = core::array::from_fn(|i| {
                    p.def == args.get(i).map_or(core::ptr::null_mut(), |arg| arg.0)
                });
                (p.offset, p.is_float, aliases)
            })
            .collect()
    }

    pub(super) fn scratch_bytes(&self) -> u32 {
        self.scratch
    }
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
        match &self.blocks {
            Blocks::Native(map, same_block) => {
                // SAFETY: The map, LLVM block and NIR definition all belong to
                // this translation. The callback only reads the map.
                unsafe { same_block(*map, block, value) }
            }
            #[cfg(native_reflection_test)]
            Blocks::Fixture(b, mapped) => mapped.contains(&Some(block)) && b.in_entry(value),
        }
    }
}
