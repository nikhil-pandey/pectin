//! Mesa access for workgroup coarsening. Only the driver can change control
//! flow or unlink instructions. The policy sees read-only graph identities
//! and, during emission, a borrowed cursor with no structural operations.
#![allow(
    unsafe_code,
    reason = "Borrow Mesa's private graph and builder APIs in mfcs_coarsen.h"
)]

pub(crate) mod analysis;
pub(crate) mod hoist;
pub(crate) mod instructions;
pub(crate) mod passes;
#[cfg(native_coarsen_test)]
mod workload;

use crate::coarsen::{self, Edit, Item, Kind, List, Pass, Piece};
use crate::compiler::variant::CleanupPass;
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

// Identities are invariant over one synchronous pass and never dereferenced
// by Rust. Mesa owns the graph, builder storage and all newly allocated values.
macro_rules! handles {
    ($($vis:vis $name:ident),*) => {$(
        #[repr(transparent)]
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
         $vis struct $name<'a>(NonNull<c_void>, PhantomData<fn(&'a ()) -> &'a ()>);
    )*};
}
handles!(Ctx, Source, Builder, If, Loop);
handles!(pub(crate) Instr, pub(crate) Flow, pub(crate) Def, pub(crate) Var);

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Site<'a> {
    instr: Option<Instr<'a>>,
    node: Option<Flow<'a>>,
}

impl<'a> Site<'a> {
    pub(crate) fn instr(self) -> Option<Instr<'a>> {
        self.instr
    }
    pub(crate) fn flow(self) -> Option<Flow<'a>> {
        self.node
    }
    pub(crate) fn instruction(instr: Instr<'a>) -> Self {
        Self {
            instr: Some(instr),
            node: None,
        }
    }
    pub(crate) fn control(flow: Flow<'a>) -> Self {
        Self {
            instr: None,
            node: Some(flow),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Shape {
    pub(crate) components: u32,
    pub(crate) bits: u32,
}

#[repr(C)]
struct Fields {
    name: *const c_char,
    ty: u8,
    scope: u8,
    dimension: u8,
    jump: u8,
    coherent: bool,
    fixed: bool,
    divergent: bool,
    barriers: bool,
}

impl Fields {
    /// # Safety
    /// Only use a record returned by wg_instruction, with a null name or
    /// a pointer to a NUL-terminated name in Mesa's intrinsic table.
    unsafe fn instruction(&self) -> Kind {
        let name = if self.name.is_null() {
            &[][..]
        } else {
            // SAFETY: Mesa's static name outlives this instruction.
            unsafe { CStr::from_ptr(self.name) }.to_bytes()
        };
        Kind::instruction(
            self.ty,
            name,
            self.scope,
            self.dimension,
            self.jump,
            self.coherent,
            self.fixed,
        )
    }
}

#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Name {
    Counter,
    Phi,
    PhiSlot,
    Slot,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Edge<'a> {
    src: Source<'a>,
    pub(crate) def: Def<'a>,
    pub(crate) site: Site<'a>,
}

// A block can be split during edits. Its handle stays in this cursor and
// never gets stored in a Site returned to the workgroup planner.
#[repr(C)]
#[derive(Default)]
struct Cursor<'a> {
    node: Option<Flow<'a>>,
    instruction: Option<Instr<'a>>,
}

const _: () = {
    assert!(size_of::<Fields>() == 16 && align_of::<Fields>() == 8);
    assert!(offset_of!(Fields, name) == 0 && offset_of!(Fields, ty) == 8);
    assert!(offset_of!(Fields, scope) == 9 && offset_of!(Fields, dimension) == 10);
    assert!(offset_of!(Fields, jump) == 11 && offset_of!(Fields, coherent) == 12);
    assert!(offset_of!(Fields, fixed) == 13 && offset_of!(Fields, divergent) == 14);
    assert!(offset_of!(Fields, barriers) == 15);
    assert!(size_of::<Cursor>() == 16 && align_of::<Cursor>() == 8);
    assert!(offset_of!(Cursor, node) == 0 && offset_of!(Cursor, instruction) == 8);
    assert!(size_of::<Edge>() == 32 && align_of::<Edge>() == 8);
    assert!(
        offset_of!(Edge, src) == 0 && offset_of!(Edge, def) == 8 && offset_of!(Edge, site) == 16
    );
};

// These capabilities have no public constructor. In particular, immutable
// uniform analysis receives only Read and never a context or a builder.
pub(crate) struct Read<'a>(&'a Ops<'a>);
pub(crate) struct Graph<'a> {
    read: Read<'a>,
    ctx: Ctx<'a>,
}
pub(crate) struct Emit<'a> {
    ops: &'a Ops<'a>,
    builder: Builder<'a>,
}

// SAFETY: The table layout, slot offsets and signatures match
// WG_OPERATIONS in mfcs_coarsen.h. Structural callbacks remain private
// unsafe function pointers. Only straight-line emission is wrapped here.
macro_rules! operations {
    ($( $index:literal $name:ident($($ty:ty),*) -> $result:ty; )*
     @emit $( $slot:literal $op:ident($($param:ident:$input:ty),* $(,)?) -> $out:ty; )*) => {
        #[repr(C)]
        struct Ops<'a> {
            $( $name: unsafe extern "C" fn($($ty),*) -> $result, )*
            $( $op: unsafe extern "C" fn(Builder<'a>, $($input),*) -> Option<$out>, )*
        }
        const _: () = {
            $(assert!(offset_of!(Ops, $name) == $index * 8);)*
            $(assert!(offset_of!(Ops, $op) == $slot * 8);)*
        };
        impl<'a> Emit<'a> {
            $(
                pub(crate) fn $op(&self, $($param:$input),*) -> $out {
                    $($param.validate(self.ops);)*
                    // SAFETY: This cursor is borrowed only during emission
                    // into its current block. All operands belong to the same
                    // shader, and any definitions have been checked for liveness.
                    unsafe { (self.ops.$op)(self.builder, $($param),*) }
                        .expect(concat!("Mesa returned null for ", stringify!($op)))
                }
            )*
        }
    };
}

operations! {
    0 prepare(Ctx<'a>) -> bool;
    1 finish(Ctx<'a>) -> ();
    2 instruction(Instr<'a>) -> Fields;
    3 next_site(Ctx<'a>, Option<Flow<'a>>, bool, &mut Cursor<'a>, &mut MaybeUninit<Site<'a>>, &mut MaybeUninit<Fields>) -> bool;
    4 sources(Site<'a>, *mut Edge<'a>, usize) -> usize;
    5 next_use(Def<'a>, Option<Source<'a>>, &mut MaybeUninit<Edge<'a>>) -> bool;
    6 def(Instr<'a>) -> Option<Def<'a>>;
    7 producer(Def<'a>) -> Instr<'a>;
    8 shape(Def<'a>) -> Shape;
    9 deref(Instr<'a>) -> Option<Var<'a>>;
    10 phis(Ctx<'a>, Flow<'a>, bool) -> ();
    11 first_phi(Ctx<'a>) -> Option<Def<'a>>;
    12 lower_phi(Ctx<'a>, Var<'a>) -> ();
    13 hoist(Ctx<'a>, Instr<'a>) -> ();
    14 rewrite(Source<'a>, Def<'a>) -> ();
    15 replace(Def<'a>, Def<'a>) -> ();
    16 remove(Instr<'a>) -> ();
    17 store(Builder<'a>, Var<'a>, Def<'a>, u32) -> ();
    18 pop_if(Builder<'a>, If<'a>) -> ();
    19 pop_loop(Builder<'a>, Loop<'a>) -> ();
    20 break_loop(Builder<'a>) -> ();
    21 variable(Ctx<'a>, Shape, Name) -> Option<Var<'a>>;
    22 split(Flow<'a>, Site<'a>) -> Option<Flow<'a>>;
    23 extract(Ctx<'a>, Site<'a>, Site<'a>) -> Option<Builder<'a>>;
    24 reinsert(Ctx<'a>, Option<If<'a>>, Def<'a>) -> Option<Builder<'a>>;
    25 at_entry(Ctx<'a>) -> Option<Builder<'a>>;
    26 at_site(Ctx<'a>, Site<'a>) -> Option<Builder<'a>>;
    27 after_def(Ctx<'a>, Def<'a>) -> Option<Builder<'a>>;
    28 push_loop(Builder<'a>) -> Option<Loop<'a>>;
    29 push_if(Builder<'a>, Def<'a>) -> Option<If<'a>>;
    30 load(Builder<'a>, Var<'a>) -> Option<Def<'a>>;
    31 undef(Builder<'a>, u32, u32) -> Option<Def<'a>>;
    @emit
    32 constant(x: i32) -> Def<'a>;
    33 extent(x: i32, y: i32, z: i32) -> Def<'a>;
    34 group_id() -> Def<'a>;
    35 local_index() -> Def<'a>;
    36 copy(value: Def<'a>) -> Def<'a>;
    37 channel(value: Def<'a>, index: u32) -> Def<'a>;
    38 vec2(x: Def<'a>, y: Def<'a>) -> Def<'a>;
    39 vec3(x: Def<'a>, y: Def<'a>, z: Def<'a>) -> Def<'a>;
    40 vec4(x: Def<'a>, y: Def<'a>, z: Def<'a>, w: Def<'a>) -> Def<'a>;
    41 pack(low: Def<'a>, high: Def<'a>) -> Def<'a>;
    42 low(word: Def<'a>) -> Def<'a>;
    43 high(word: Def<'a>) -> Def<'a>;
    44 convert(value: Def<'a>, bits: u32) -> Def<'a>;
    45 select(test: Def<'a>, yes: Def<'a>, no: Def<'a>) -> Def<'a>;
    46 eq(value: Def<'a>, other: u64) -> Def<'a>;
    47 ge(value: Def<'a>, other: u64) -> Def<'a>;
    48 lt(value: Def<'a>, other: u64) -> Def<'a>;
    49 shr(value: Def<'a>, shift: u32) -> Def<'a>;
    50 div(value: Def<'a>, other: u64) -> Def<'a>;
    51 rem(value: Def<'a>, other: u64) -> Def<'a>;
    52 add_imm(value: Def<'a>, other: u64) -> Def<'a>;
    53 mul_imm(value: Def<'a>, other: u64) -> Def<'a>;
    54 add(x: Def<'a>, y: Def<'a>) -> Def<'a>;
    55 mul(x: Def<'a>, y: Def<'a>) -> Def<'a>;
    56 unsigned_lt(x: Def<'a>, y: Def<'a>) -> Def<'a>;
    57 and(x: Def<'a>, y: Def<'a>) -> Def<'a>;
}

const _: () = {
    assert!(size_of::<Site>() == 16 && align_of::<Site>() == 8);
    assert!(offset_of!(Site, instr) == 0 && offset_of!(Site, node) == 8);
    assert!(size_of::<Shape>() == 8 && align_of::<Shape>() == 4);
    assert!(offset_of!(Shape, components) == 0 && offset_of!(Shape, bits) == 4);
    assert!(size_of::<Ops>() == 58 * 8 && align_of::<Ops>() == 8);
};

trait Operand<'a> {
    fn validate(&self, _ops: &Ops<'a>) {}
}
impl Operand<'_> for i32 {}
impl Operand<'_> for u32 {}
impl Operand<'_> for u64 {}
impl<'a> Operand<'a> for Def<'a> {
    fn validate(&self, ops: &Ops<'a>) {
        // SAFETY: Mesa retains instruction storage until cleanup. wg_shape
        // verifies that the producer is still linked before exposing its type.
        unsafe { (ops.shape)(*self) };
    }
}

impl Shape {
    fn check(self) {
        assert!(
            matches!(self.components, 1..=5 | 8 | 16) && matches!(self.bits, 1 | 8 | 16 | 32 | 64)
        );
    }
}

impl<'a> Emit<'a> {
    pub(crate) fn store(&self, var: Var<'a>, value: Def<'a>) {
        // SAFETY: wg_shape checks that this pass-local definition is live.
        let shape = unsafe { (self.ops.shape)(value) };
        shape.check();
        // SAFETY: Variables live through the pass. The mask covers exactly
        // the components of the stored value, and this cursor is current.
        unsafe { (self.ops.store)(self.builder, var, value, (1 << shape.components) - 1) };
    }

    pub(crate) fn load(&self, var: Var<'a>) -> Def<'a> {
        // SAFETY: The temporary and the current cursor belong to this shader.
        unsafe { (self.ops.load)(self.builder, var) }.expect("Mesa failed to load a round variable")
    }

    pub(crate) fn undef(&self, shape: Shape) -> Def<'a> {
        shape.check();
        // SAFETY: The requested shape fits one Mesa definition.
        unsafe { (self.ops.undef)(self.builder, shape.components, shape.bits) }
            .expect("Mesa failed to initialize a round variable")
    }
}

impl<'a> Read<'a> {
    pub(crate) fn producer(&self, def: Def<'a>) -> Instr<'a> {
        // SAFETY: Every definition comes from this graph and retains its
        // enclosing instruction, which wg_producer checks for membership.
        unsafe { (self.0.producer)(def) }
    }

    pub(crate) fn kind(&self, i: Instr<'a>) -> Kind {
        // SAFETY: wg_instruction verifies membership and returns a static
        // intrinsic name or null. No graph references leave the projection.
        unsafe { (self.0.instruction)(i).instruction() }
    }

    pub(crate) fn operands(&self, site: Site<'a>) -> Vec<Edge<'a>> {
        // SAFETY: With zero capacity wg_sources counts the operands of
        // this linked site without accessing the output pointer.
        let count = unsafe { (self.0.sources)(site, core::ptr::null_mut(), 0) };
        let mut edges = Vec::with_capacity(count);
        if count != 0 {
            // SAFETY: No graph edits intervene. Mesa writes at most count
            // complete records, in source order, and retains no pointer.
            // Publish the initialized prefix only after verifying its size.
            unsafe {
                let written = (self.0.sources)(site, edges.as_mut_ptr(), count);
                assert_eq!(written, count);
                edges.set_len(written);
            }
        }
        edges
    }
}

impl<'a> Graph<'a> {
    pub(crate) fn read(&self) -> &Read<'a> {
        &self.read
    }

    pub(crate) fn walk(&self, parent: Option<Flow<'a>>, alternate: bool) -> Vec<(Site<'a>, Kind)> {
        let mut items = Vec::new();
        let mut cursor = Cursor::default();
        let mut site = MaybeUninit::uninit();
        let mut fields = MaybeUninit::uninit();
        // SAFETY: The entry point and optional parent belong to this graph.
        // The list stays immutable until this private cursor is discarded.
        while unsafe {
            (self.read.0.next_site)(
                self.ctx,
                parent,
                alternate,
                &mut cursor,
                &mut site,
                &mut fields,
            )
        } {
            // SAFETY: Each advance fills both records. Instruction records
            // come from wg_instruction, including its static name contract.
            let (site, fields) = unsafe { (site.assume_init_read(), fields.assume_init_read()) };
            let kind = if site.flow().is_some() {
                Kind::flow(fields.ty, fields.divergent)
            } else {
                // SAFETY: This is the instruction case of wg_next_site.
                unsafe { fields.instruction() }
            };
            if !fields.barriers || kind.control_instruction() {
                items.push((site, kind));
            }
        }
        items
    }

    pub(crate) fn operands(&self, site: Site<'a>) -> Vec<Edge<'a>> {
        self.read.operands(site)
    }

    pub(crate) fn uses(&self, def: Def<'a>) -> Vec<Edge<'a>> {
        let mut edges = Vec::new();
        let mut previous = None;
        let mut edge = MaybeUninit::uninit();
        // SAFETY: The producer stays linked. Only pass back the most
        // recent use of the same definition, with no edits between steps.
        while unsafe { (self.read.0.next_use)(def, previous, &mut edge) } {
            // SAFETY: A successful advance initialized the whole edge,
            // including the identity of an owning if or instruction.
            let next = unsafe { edge.assume_init_read() };
            previous = Some(next.src);
            edges.push(next);
        }
        edges
    }

    pub(crate) fn def(&self, i: Instr<'a>) -> Option<Def<'a>> {
        // SAFETY: wg_def checks membership and permits instructions with no result.
        unsafe { (self.read.0.def)(i) }
    }

    pub(crate) fn shape(&self, def: Def<'a>) -> Shape {
        // SAFETY: wg_shape checks that this pass-local definition is live.
        unsafe { (self.read.0.shape)(def) }
    }

    pub(crate) fn deref(&self, i: Instr<'a>) -> Option<Var<'a>> {
        // SAFETY: wg_deref checks membership and the intrinsic kind before
        // accessing the direct-variable operand.
        unsafe { (self.read.0.deref)(i) }
    }

    pub(crate) fn variable(&self, shape: Shape, name: Name) -> Var<'a> {
        shape.check();
        // SAFETY: Preparation established the entry point. Adding a local
        // does not invalidate graph identities or an active builder.
        unsafe { (self.read.0.variable)(self.ctx, shape, name) }
            .expect("Mesa failed to create a round variable")
    }
}

/// # Safety
/// The graph must be exclusively borrowed after preparation. The items must
/// be a nonempty contiguous run of the original control-flow list for this
/// segment, consumed once. No other edit may be in progress.
unsafe fn segment<'a>(graph: &Graph<'a>, pass: &mut Pass<'a>, id: u32, items: &[Item<'a>]) {
    let ops = graph.read.0;
    let ctx = graph.ctx;
    // SAFETY: The schedule partitions each list into disjoint runs. Mesa
    // verifies the endpoints are linked and ordered before splitting blocks.
    let builder = unsafe { (ops.extract)(ctx, items[0].site, items.last().unwrap().site) }
        .expect("Mesa failed to extract a workgroup segment");
    let b = Emit { ops, builder };
    pass.initialize(&b, id);
    // SAFETY: The extraction cursor is current. Each nested region is
    // closed on the same builder, last opened first, before leaving this call.
    let lp = unsafe { (ops.push_loop)(builder) }.expect("Mesa failed to create a round loop");
    let number = b.load(pass.counter);
    let done = b.ge(number, pass.rounds.into());
    // SAFETY: done is a fresh scalar comparison inside this loop.
    let exit = unsafe { (ops.push_if)(builder, done) }.expect("Mesa failed to create an exit");
    // SAFETY: This if belongs to lp and contains only its conditional break.
    unsafe { (ops.break_loop)(builder) };
    // SAFETY: exit is the innermost open region on this builder.
    unsafe { (ops.pop_if)(builder, exit) };
    let mut round = pass.round(&b, number);
    let guard = pass.guard(&b, &round).map(|test| {
        // SAFETY: test is the scalar partial-round predicate just emitted.
        unsafe { (ops.push_if)(builder, test) }.expect("Mesa failed to guard the final round")
    });

    for value in pass.inputs(id) {
        let mut local = graph
            .uses(value.def)
            .into_iter()
            .filter(|e| pass.in_segment(e.site, id))
            .peekable();
        if local.peek().is_none() {
            continue;
        }
        let loaded = value.load(&b, number);
        for edge in local {
            // SAFETY: These are the current uses of value.def. Only loads
            // and selects were inserted since collecting them.
            unsafe { (ops.rewrite)(edge.src, loaded) };
        }
    }

    // SAFETY: Exactly one extraction is pending. The guard, when present,
    // is the current region and the virtual index dominates its body.
    let builder_top = unsafe { (ops.reinsert)(ctx, guard, round.index) }
        .expect("Mesa failed to reinsert a workgroup segment");
    let top = Emit {
        ops,
        builder: builder_top,
    };
    coarsen::visit(items, &mut |site, kind| {
        let Some(instr) = site.instr() else { return };
        if !kind.needs_rewrite() {
            return;
        }
        // SAFETY: The adapter checks site membership. This scratch cursor
        // is not exposed beyond the call that computes a replacement.
        let at = unsafe { (ops.at_site)(ctx, site) }.expect("Mesa failed to position a builder");
        let edit = pass.rewrite(
            graph,
            &top,
            &Emit { ops, builder: at },
            &mut round,
            site,
            kind,
        );
        match edit {
            Edit::Keep => {}
            Edit::RemoveStore => {
                // SAFETY: This original store is visited once. wg_remove
                // checks the kind and both list links before unlinking it.
                unsafe { (ops.remove)(instr) };
            }
            Edit::Replace(value) => {
                let old = graph.def(instr).expect("expected an SSA definition");
                // SAFETY: The replacement was emitted before the original.
                // wg_replace checks liveness, type and distinctness.
                unsafe { (ops.replace)(old, value) };
            }
        }
    });
    for value in pass.outputs(id) {
        // SAFETY: The current producer, updated by rewrite, is still
        // linked. This cursor is used before requesting another one.
        let after =
            unsafe { (ops.after_def)(ctx, value.def) }.expect("Mesa failed to position a store");
        value.save(
            &Emit {
                ops,
                builder: after,
            },
            number,
        );
    }
    if let Some(guard) = guard {
        // SAFETY: The guard remained innermost on the body cursor.
        unsafe { (ops.pop_if)(builder, guard) };
    }
    b.store(pass.counter, b.add_imm(number, 1));
    // SAFETY: All nested regions are closed. No cursor escapes this call.
    unsafe { (ops.pop_loop)(builder, lp) };
}

/// # Safety
/// Preparation must have succeeded for the exclusive context supplied to
/// pectin_coarsen. No other shader pass can run before this function returns.
unsafe fn transform<'a>(
    ops: &'a Ops<'a>,
    ctx: Ctx<'a>,
    logical: [u32; 3],
    count: u32,
) -> Option<()> {
    let graph = Graph {
        read: Read(ops),
        ctx,
    };
    let mut pass = Pass::new(&graph, logical, count);
    List::read(&graph, None, false).joins(false, &mut |flow, header| {
        // SAFETY: Joins are visited before any control-flow extraction.
        // Each call resets the merge block and its after-phis cursor.
        unsafe { (ops.phis)(ctx, flow, header) };
        // SAFETY: Only the first remaining phi is queried. No block is
        // moved or deleted while this cursor is in use.
        while let Some(def) = unsafe { (ops.first_phi)(ctx) } {
            let var = pass.phi(&graph, graph.shape(def))?;
            // SAFETY: The current phi has the shape of the new temporary.
            // Its removal advances the run and preserves the load cursor.
            unsafe { (ops.lower_phi)(ctx, var) };
        }
        Some(())
    })?;

    // Discard the original traversal before visiting the new dereferences.
    let mut body = List::read(&graph, None, false);
    body.split_prefixes(&graph, &mut |flow, stop| {
        // SAFETY: wg_split checks the stop belongs to this then-list.
        // Extraction and reinsertion are one synchronous Mesa operation.
        unsafe { (ops.split)(flow, stop) }.expect("Mesa failed to split a conditional prefix")
    });
    body.hoist(&mut |i| {
        // SAFETY: wg_hoist checks kind and membership before the move.
        unsafe { (ops.hoist)(ctx, i) };
    });
    pass.plan(&graph, &body)?;
    let mut pieces = Vec::new();
    pass.pieces(&body, &mut pieces)?;
    for piece in pieces {
        match piece {
            Piece::Collective(site) => {
                for edge in graph.operands(site) {
                    // SAFETY: This is the current branch or flush. Each
                    // scratch cursor is dropped before visiting the next edge.
                    let at = unsafe { (ops.at_site)(ctx, site) }
                        .expect("Mesa failed to position a collective");
                    if let Some(value) = pass.collective_input(&Emit { ops, builder: at }, edge.def)
                    {
                        // SAFETY: Only a load and unpack were inserted since
                        // collecting this still-attached operand.
                        unsafe { (ops.rewrite)(edge.src, value) };
                    }
                }
            }
            Piece::Segment(id, items) => {
                // SAFETY: pieces partitions each list in order. Earlier
                // edits keep all unvisited instructions and nodes linked.
                unsafe { segment(&graph, &mut pass, id, items) };
            }
        }
    }
    // SAFETY: No structural edit is pending. Only stores to the pass's
    // temporary variables are inserted at the entry cursor.
    let entry = unsafe { (ops.at_entry)(ctx) }.expect("Mesa failed to position the entry cursor");
    pass.initialize_phis(&Emit {
        ops,
        builder: entry,
    });
    Some(())
}

/// # Safety
/// Supply the immutable wg_ops table, an exclusive live wg_context tied to
/// the entry point of one valid compute shader, and three initialized logical
/// dimensions. Each synchronous callback must honor its Mesa signature,
/// produce the documented tags and valid pass-local identities, retain no
/// visitor data, and never unwind.
unsafe fn apply_coarsening<'a>(
    ops: &'a Ops<'a>,
    ctx: Ctx<'a>,
    logical: &[u32; 3],
    mut cleanup: impl FnMut(CleanupPass) -> bool,
) -> bool {
    use CleanupPass::{DeadCode, LowerVarsToSsa, RemoveDeadVariables};

    let Some(count) = coarsen::logical_count(*logical) else {
        return false;
    };
    cleanup(LowerVarsToSsa);
    cleanup(RemoveDeadVariables);
    // SAFETY: The caller supplied a fresh, exclusive context. No handle
    // into the shader has yet been lent to Rust.
    if !unsafe { (ops.prepare)(ctx) } {
        return false;
    }
    // SAFETY: Preparation established the entry point. transform owns
    // every traversal, variable, instruction handle and builder until return.
    if unsafe { transform(ops, ctx, *logical, count) }.is_none() {
        return false;
    }
    // SAFETY: transform has returned and dropped all graph state. DCE
    // and SSA conversion may now invalidate every pass-local handle.
    unsafe { (ops.finish)(ctx) };
    cleanup(DeadCode);
    cleanup(RemoveDeadVariables);
    cleanup(LowerVarsToSsa);
    cleanup(DeadCode);
    cleanup(RemoveDeadVariables);
    true
}

#[cfg(feature = "comparison")]
/// # Safety
/// The fixture provides the exclusive shader, live workgroup context,
/// logical dimensions and callbacks described by apply_coarsening.
// SAFETY: Sole comparison export for coarsen_workgroup in mfcs_coarsen.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_coarsen<'a>(
    ops: &'a Ops<'a>,
    ctx: Ctx<'a>,
    logical: &[u32; 3],
    shader: *mut c_void,
    cleanup: unsafe extern "C" fn(*mut c_void, CleanupPass) -> bool,
) -> bool {
    // SAFETY: The fixture owns the clone through the final cleanup pass.
    unsafe { apply_coarsening(ops, ctx, logical, |pass| cleanup(shader, pass)) }
}

#[cfg(any(native_coarsen_test, native_variant_test))]
/// # Safety
/// The builder must retain the definition and its entire source graph
/// during these read-only walks of the same live Mesa instructions.
pub(crate) unsafe fn check_uniform(value: NonNull<c_void>) {
    // SAFETY: The adapter supplies the immutable wg_operations table and
    // the original independent walk, both on opaque Mesa definition handles.
    unsafe extern "C" {
        fn pectin_fixture_workgroup() -> *const c_void;
        fn pectin_reference_uniform(value: NonNull<c_void>) -> bool;
    }
    // SAFETY: The definition and all of its operand links remain live.
    // Borrow their identities for this synchronous classification only.
    unsafe {
        let read = Read(&*pectin_fixture_workgroup().cast::<Ops<'_>>());
        let def = Def(value, PhantomData);
        assert_eq!(
            coarsen::uniform(&read, def, 0),
            pectin_reference_uniform(value),
            "uniform classification mismatch"
        );
    }
}
