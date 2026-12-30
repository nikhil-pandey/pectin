//! Run a logical Metal threadgroup in rounds on one V3D workgroup.
//! Keep barriers outside the round loops and save live SSA values in
//! per-round variables, which Mesa lowers back to registers at the end.
#![forbid(unsafe_code)]

pub(crate) mod hoist;

use crate::coarsen_ffi::{Def, Emit, Flow, Graph, Instr, Name, Read, Shape, Site, Var};
use std::collections::{HashMap, HashSet};

const HARDWARE: u32 = 256;
const MAX_LOGICAL: u32 = 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Other,
    Nop,
    If,
    Loop,
    Jump { returns: bool },
    Phi,
    Constant,
    Alu,
    Barrier,
    Flush,
    DeferredFlush { fixed: bool },
    GroupId,
    GroupCount,
    GroupSize,
    Ubo,
    LocalIndex,
    LocalId,
    GlobalId,
    SubgroupId,
    SubgroupCount,
    Load,
    Store,
    UnevenLoop,
}

impl Kind {
    // The native cursor checks the Mesa tags in mfcs_coarsen.h. A memory-only
    // barrier has no execution scope. Only a promoted store is collective.
    pub(crate) fn instruction(
        ty: u8,
        name: &[u8],
        scope: u8,
        dimension: u8,
        jump: u8,
        coherent: bool,
        fixed: bool,
    ) -> Self {
        match ty {
            0 => Self::Alu,
            4 => match name {
                b"barrier" if scope != 0 => Self::Barrier,
                b"image_store" if dimension == 9 && coherent => Self::Flush,
                b"image_store" if dimension == 9 => Self::DeferredFlush { fixed },
                b"nop" => Self::Nop,
                b"load_workgroup_id" => Self::GroupId,
                b"load_num_workgroups" => Self::GroupCount,
                b"load_workgroup_size" => Self::GroupSize,
                b"load_ubo" => Self::Ubo,
                b"load_local_invocation_index" => Self::LocalIndex,
                b"load_local_invocation_id" => Self::LocalId,
                b"load_global_invocation_id" => Self::GlobalId,
                b"load_subgroup_id" => Self::SubgroupId,
                b"load_num_subgroups" => Self::SubgroupCount,
                b"load_deref" => Self::Load,
                b"store_deref" => Self::Store,
                _ => Self::Other,
            },
            5 | 7 => Self::Constant,
            6 => Self::Jump { returns: jump == 0 },
            8 => Self::Phi,
            _ => Self::Other,
        }
    }

    pub(crate) fn flow(ty: u8, divergent: bool) -> Self {
        match ty {
            1 => Self::If,
            2 if divergent => Self::UnevenLoop,
            2 => Self::Loop,
            _ => unreachable!("Mesa returned a non-control node"),
        }
    }

    fn jump(self) -> bool {
        matches!(self, Self::Jump { .. })
    }

    pub(crate) fn control_instruction(self) -> bool {
        self.collective() || self.jump()
    }

    fn hoistable(self) -> bool {
        matches!(self, Self::Constant | Self::GroupId | Self::GroupCount)
    }

    pub(crate) fn needs_rewrite(self) -> bool {
        matches!(
            self,
            Self::Store
                | Self::Load
                | Self::LocalIndex
                | Self::LocalId
                | Self::GlobalId
                | Self::GroupSize
                | Self::SubgroupId
                | Self::SubgroupCount
        )
    }

    fn collective(self) -> bool {
        matches!(self, Self::Barrier | Self::Flush)
    }
}

pub(crate) fn uniform<'a>(ops: &Read<'a>, def: Def<'a>, depth: u32) -> bool {
    if depth > 16 {
        return false;
    }
    let i = ops.producer(def);
    match ops.kind(i) {
        Kind::Constant | Kind::GroupId | Kind::GroupCount | Kind::GroupSize => true,
        Kind::Ubo | Kind::Alu => ops
            .operands(Site::instruction(i))
            .iter()
            .all(|edge| uniform(ops, edge.def, depth + 1)),
        _ => false,
    }
}

// Flatten basic blocks in each list. An if has two children and a loop
// has one. Jumps in nested loops do not leave the enclosing loop.
#[derive(Default)]
pub(crate) struct List<'a> {
    items: Vec<Item<'a>>,
    barrier: bool,
    jump: bool,
}

pub(crate) struct Item<'a> {
    pub(crate) site: Site<'a>,
    pub(crate) kind: Kind,
    children: Vec<List<'a>>,
}

impl<'a> Item<'a> {
    fn barrier(&self) -> bool {
        self.kind.collective() || self.children.iter().any(|child| child.barrier)
    }

    fn jump(&self) -> bool {
        self.kind.jump() || (self.kind == Kind::If && self.children.iter().any(|child| child.jump))
    }

    fn boundary(&self, in_barrier_loop: bool) -> bool {
        self.barrier() || (in_barrier_loop && self.jump())
    }
}

pub(crate) fn visit<'a>(items: &[Item<'a>], f: &mut impl FnMut(Site<'a>, Kind)) {
    for item in items {
        f(item.site, item.kind);
        for child in &item.children {
            visit(&child.items, f);
        }
    }
}

impl<'a> List<'a> {
    pub(crate) fn read(ops: &Graph<'a>, parent: Option<Flow<'a>>, alternate: bool) -> Self {
        let mut list = Self::default();
        for (site, kind) in ops.walk(parent, alternate) {
            let children = match kind {
                Kind::If => vec![
                    Self::read(ops, site.flow(), false),
                    Self::read(ops, site.flow(), true),
                ],
                Kind::Loop => vec![Self::read(ops, site.flow(), false)],
                _ => Vec::new(),
            };
            let item = Item {
                site,
                kind,
                children,
            };
            list.barrier |= item.barrier();
            list.jump |= item.jump();
            list.items.push(item);
        }
        list
    }

    // A one-sided branch can share its barrier-free prefix with the
    // previous segment only when every use, including if conditions,
    // stays in that prefix. This keeps e.g. half4 blur pixels in registers.
    fn prefix(&self, ops: &Graph<'a>) -> Option<usize> {
        let end = self.items.iter().position(Item::barrier)?;
        let prefix = &self.items[..end];
        if end == 0
            || prefix
                .iter()
                .any(|item| item.kind == Kind::Phi || item.jump())
        {
            return None;
        }
        let mut sites = HashSet::new();
        visit(prefix, &mut |site, _| {
            sites.insert(site);
        });
        let escapes = sites
            .iter()
            .filter_map(|site| site.instr().and_then(|i| ops.def(i)))
            .any(|d| ops.uses(d).iter().any(|edge| !sites.contains(&edge.site)));
        (!escapes).then_some(end)
    }

    pub(crate) fn split_prefixes(
        &mut self,
        ops: &Graph<'a>,
        split: &mut impl FnMut(Flow<'a>, Site<'a>) -> Flow<'a>,
    ) {
        let mut items = Vec::with_capacity(self.items.len());
        for mut item in self.items.drain(..) {
            // Only visit ifs here. The original pass leaves loop bodies intact.
            if item.kind == Kind::If {
                for child in &mut item.children {
                    child.split_prefixes(ops, split);
                }
                if item.children[1].items.is_empty()
                    && item.children[0].barrier
                    && let Some(end) = item.children[0].prefix(ops)
                {
                    let body = &mut item.children[0].items;
                    let node = split(item.site.flow().unwrap(), body[end].site);
                    let prefix = Self {
                        items: body.drain(..end).collect(),
                        ..Self::default()
                    };
                    items.push(Item {
                        site: Site::control(node),
                        kind: Kind::If,
                        children: vec![prefix, Self::default()],
                    });
                }
            }
            items.push(item);
        }
        self.items = items;
    }

    pub(crate) fn hoist(&mut self, move_to_entry: &mut impl FnMut(Instr<'a>)) {
        self.items.retain_mut(|item| {
            if item.kind.hoistable() {
                move_to_entry(item.site.instr().unwrap());
                return false;
            }
            for child in &mut item.children {
                child.hoist(move_to_entry);
            }
            true
        });
    }
}

// Segment zero runs once for the hardware workgroup. Constants and
// workgroup IDs moved to the entry block also belong to segment zero.
#[derive(Default)]
struct Placement<'a> {
    segments: HashMap<Site<'a>, u32>,
    last: u32,
}

impl<'a> Placement<'a> {
    fn get(&self, site: Site<'a>) -> u32 {
        self.segments.get(&site).copied().unwrap_or(0)
    }

    fn assign(&mut self, ops: &Graph<'a>, list: &List<'a>, in_barrier_loop: bool) {
        let mut current = 0;
        for item in &list.items {
            if item.boundary(in_barrier_loop) || item.kind.jump() {
                // All invocations leave a barrier loop in the same round.
                // A conditional exit in that loop therefore runs once.
                current = 0;
                for child in &item.children {
                    self.assign(ops, child, in_barrier_loop || item.kind == Kind::Loop);
                }
                continue;
            }
            if current == 0 {
                if matches!(item.kind, Kind::Alu | Kind::Ubo | Kind::GroupSize)
                    && ops
                        .operands(item.site)
                        .iter()
                        .all(|src| self.get(src.site) == 0)
                {
                    continue;
                }
                self.last += 1;
                current = self.last;
            }
            self.segments.insert(item.site, current);
            for child in &item.children {
                visit(&child.items, &mut |site, _| {
                    self.segments.insert(site, current);
                });
            }
        }
    }
}

// As in the native pass, slot identities fit inside each record. Only
// growing the enclosing phi and live-value tables needs a reservation.
struct Slots<'a> {
    shape: Shape,
    vars: [Var<'a>; (MAX_LOGICAL / HARDWARE) as usize],
    count: usize,
}

impl<'a> Slots<'a> {
    fn new(graph: &Graph<'a>, shape: Shape, count: u32, phi: bool) -> Self {
        let name = if phi { Name::PhiSlot } else { Name::Slot };
        let count = count as usize;
        let mut vars = [graph.variable(shape, name); (MAX_LOGICAL / HARDWARE) as usize];
        for var in &mut vars[1..count] {
            *var = graph.variable(shape, name);
        }
        Self { shape, vars, count }
    }

    fn initialize(&self, b: &Emit<'a>) {
        let undef = b.undef(self.shape);
        for &var in &self.vars[..self.count] {
            b.store(var, undef);
        }
    }

    fn load(&self, b: &Emit<'a>, round: Def<'a>) -> Def<'a> {
        let (&last, rest) = self.vars[..self.count].split_last().unwrap();
        let mut value = b.load(last);
        for (i, &var) in rest.iter().enumerate().rev() {
            value = b.select(b.eq(round, i as u64), b.load(var), value);
        }
        value
    }

    fn store(&self, b: &Emit<'a>, round: Def<'a>, value: Def<'a>) {
        if self.count == 1 {
            b.store(self.vars[0], value);
            return;
        }
        for (i, &var) in self.vars[..self.count].iter().enumerate() {
            let old = b.load(var);
            let next = b.select(b.eq(round, i as u64), value, old);
            b.store(var, next);
        }
    }
}

pub(crate) struct Live<'a> {
    pub(crate) def: Def<'a>,
    segment: u32,
    packed: bool,
    slots: Slots<'a>,
}

// The same pairwise packing is used for virtual registers and aligned
// shared-memory loads and stores.
pub(crate) fn pack_half<'a>(b: &Emit<'a>, value: Def<'a>, words: u32) -> Def<'a> {
    let word = |i| b.pack(b.channel(value, i), b.channel(value, i + 1));
    let low = word(0);
    if words == 1 {
        low
    } else {
        b.vec2(low, word(2))
    }
}

pub(crate) fn unpack_half<'a>(b: &Emit<'a>, raw: Def<'a>, words: u32) -> Def<'a> {
    let word = b.channel(raw, 0);
    let x = b.low(word);
    let y = b.high(word);
    if words == 1 {
        b.vec2(x, y)
    } else {
        let word = b.channel(raw, 1);
        b.vec4(x, y, b.low(word), b.high(word))
    }
}

impl<'a> Live<'a> {
    fn pack(&self, b: &Emit<'a>) -> Def<'a> {
        if self.packed {
            pack_half(b, self.def, self.slots.shape.components)
        } else {
            self.def
        }
    }

    fn unpack(&self, b: &Emit<'a>, raw: Def<'a>) -> Def<'a> {
        if self.packed {
            unpack_half(b, raw, self.slots.shape.components)
        } else {
            raw
        }
    }

    pub(crate) fn load(&self, b: &Emit<'a>, round: Def<'a>) -> Def<'a> {
        self.unpack(b, self.slots.load(b, round))
    }

    pub(crate) fn save(&self, b: &Emit<'a>, round: Def<'a>) {
        self.slots.store(b, round, self.pack(b));
    }
}

#[derive(Default)]
struct LiveValues<'a> {
    ordered: Vec<Live<'a>>,
    indices: HashMap<Def<'a>, usize>,
}

impl<'a> LiveValues<'a> {
    fn replace(&mut self, old: Def<'a>, new: Def<'a>) {
        if let Some(index) = self.indices.remove(&old) {
            self.ordered[index].def = new;
            self.indices.insert(new, index);
        }
    }
}

pub(crate) struct Pass<'a> {
    logical: [u32; 3],
    pub(crate) count: u32,
    pub(crate) rounds: u32,
    pub(crate) counter: Var<'a>,
    placement: Placement<'a>,
    phi_slots: Vec<Slots<'a>>,
    phis: HashMap<Var<'a>, usize>,
    live: LiveValues<'a>,
}

pub(crate) enum Piece<'b, 'a> {
    Collective(Site<'a>),
    Segment(u32, &'b [Item<'a>]),
}

pub(crate) enum Edit<'a> {
    Keep,
    RemoveStore,
    Replace(Def<'a>),
}

pub(crate) struct Round<'a> {
    pub(crate) number: Def<'a>,
    pub(crate) index: Def<'a>,
    local: Option<Def<'a>>,
    global: Option<Def<'a>>,
}

// Only joins around collectives need temporaries. Predecessor stores and
// loads after the phi run preserve simultaneous copies.
impl<'a> List<'a> {
    pub(crate) fn joins(
        &self,
        in_barrier_loop: bool,
        lower: &mut impl FnMut(Flow<'a>, bool) -> Option<()>,
    ) -> Option<()> {
        for item in &self.items {
            let Some(flow) = item.site.flow() else {
                continue;
            };
            if !item.boundary(in_barrier_loop) {
                continue;
            }
            let is_loop = item.kind == Kind::Loop;
            for child in &item.children {
                child.joins(in_barrier_loop || is_loop, lower)?;
            }
            if is_loop {
                lower(flow, true)?;
            }
            lower(flow, false)?;
        }
        Some(())
    }
}

pub(crate) fn logical_count(logical: [u32; 3]) -> Option<u32> {
    let count = logical.into_iter().fold(1u32, u32::wrapping_mul);
    (count > HARDWARE && count <= MAX_LOGICAL).then_some(count)
}

impl<'a> Pass<'a> {
    pub(crate) fn new(graph: &Graph<'a>, logical: [u32; 3], count: u32) -> Self {
        let counter = graph.variable(
            Shape {
                components: 1,
                bits: 32,
            },
            Name::Counter,
        );
        Self {
            logical,
            count,
            counter,
            rounds: count.div_ceil(HARDWARE),
            placement: Placement::default(),
            phis: HashMap::new(),
            phi_slots: Vec::new(),
            live: LiveValues::default(),
        }
    }

    pub(crate) fn phi(&mut self, graph: &Graph<'a>, shape: Shape) -> Option<Var<'a>> {
        self.phi_slots.try_reserve(1).ok()?;
        self.phis.try_reserve(1).ok()?;
        let var = graph.variable(shape, Name::Phi);
        self.phis.insert(var, self.phi_slots.len());
        self.phi_slots
            .push(Slots::new(graph, shape, self.rounds, true));
        Some(var)
    }

    pub(crate) fn plan(&mut self, graph: &Graph<'a>, body: &List<'a>) -> Option<()> {
        self.placement.assign(graph, body, false);
        self.find_live_values(graph, body)
    }

    fn find_live_values(&mut self, graph: &Graph<'a>, list: &List<'a>) -> Option<()> {
        for item in &list.items {
            let segment = self.placement.get(item.site);
            if segment != 0
                && let Some(def) = item.site.instr().and_then(|i| graph.def(i))
                && graph
                    .uses(def)
                    .iter()
                    .any(|e| self.placement.get(e.site) != segment)
            {
                self.live.ordered.try_reserve(1).ok()?;
                self.live.indices.try_reserve(1).ok()?;
                let mut shape = graph.shape(def);
                let packed = shape.bits == 16 && matches!(shape.components, 2 | 4);
                if packed {
                    shape.bits = 32;
                    shape.components /= 2;
                }
                let count = if uniform(graph.read(), def, 0) {
                    1
                } else {
                    self.rounds
                };
                let slots = Slots::new(graph, shape, count, false);
                self.live.indices.insert(def, self.live.ordered.len());
                self.live.ordered.push(Live {
                    def,
                    segment,
                    packed,
                    slots,
                });
            }
            for child in &item.children {
                self.find_live_values(graph, child)?;
            }
        }
        Some(())
    }

    pub(crate) fn inputs(&self, segment: u32) -> impl Iterator<Item = &Live<'a>> {
        self.live
            .ordered
            .iter()
            .filter(move |v| v.segment != segment)
    }

    pub(crate) fn outputs(&self, segment: u32) -> impl Iterator<Item = &Live<'a>> {
        self.live
            .ordered
            .iter()
            .filter(move |v| v.segment == segment)
    }

    pub(crate) fn in_segment(&self, site: Site<'a>, segment: u32) -> bool {
        self.placement.get(site) == segment
    }

    pub(crate) fn collective_input(&self, b: &Emit<'a>, def: Def<'a>) -> Option<Def<'a>> {
        let index = *self.live.indices.get(&def)?;
        let value = &self.live.ordered[index];
        Some(value.unpack(b, b.load(value.slots.vars[0])))
    }

    fn extent(&self, b: &Emit<'a>) -> Def<'a> {
        let [x, y, z] = self.logical.map(|n| n as i32);
        b.extent(x, y, z)
    }

    fn local_id(&self, b: &Emit<'a>, index: Def<'a>) -> Def<'a> {
        let [x, y, z] = self.logical.map(u64::from);
        let vx = b.rem(index, x);
        let row = b.div(index, x);
        let vy = if y > 1 { b.rem(row, y) } else { b.constant(0) };
        let vz = if z > 1 { b.div(row, y) } else { b.constant(0) };
        b.vec3(vx, vy, vz)
    }

    // Visit only original instructions, in Mesa order. Newly inserted derefs
    // and hardware IDs must not themselves be virtualized.
    pub(crate) fn rewrite(
        &mut self,
        graph: &Graph<'a>,
        top: &Emit<'a>,
        at: &Emit<'a>,
        round: &mut Round<'a>,
        site: Site<'a>,
        kind: Kind,
    ) -> Edit<'a> {
        let Some(instr) = site.instr() else {
            return Edit::Keep;
        };
        let mut replacement = match kind {
            Kind::Load | Kind::Store => {
                let Some(&slot) = graph.deref(instr).and_then(|v| self.phis.get(&v)) else {
                    return Edit::Keep;
                };
                let slots = &self.phi_slots[slot];
                if kind == Kind::Store {
                    slots.store(at, round.number, graph.operands(site)[1].def);
                    return Edit::RemoveStore;
                }
                slots.load(at, round.number)
            }
            Kind::LocalIndex => top.copy(round.index),
            Kind::SubgroupId => top.shr(round.index, 4),
            Kind::SubgroupCount => top.constant(self.count.div_ceil(16) as i32),
            Kind::GroupSize => self.extent(top),
            Kind::LocalId | Kind::GlobalId => {
                let id = *round
                    .local
                    .get_or_insert_with(|| self.local_id(top, round.index));
                if kind == Kind::LocalId {
                    id
                } else {
                    *round.global.get_or_insert_with(|| {
                        let group = top.group_id();
                        let size = self.extent(top);
                        top.add(top.mul(group, size), id)
                    })
                }
            }
            _ => return Edit::Keep,
        };
        let def = graph.def(instr).unwrap();
        let bits = graph.shape(def).bits;
        if graph.shape(replacement).bits != bits {
            replacement = at.convert(replacement, bits);
        }
        self.live.replace(def, replacement);
        Edit::Replace(replacement)
    }

    // Start live ranges immediately before the defining segment.
    pub(crate) fn initialize(&self, b: &Emit<'a>, segment: u32) {
        for value in &self.live.ordered {
            if value.segment == segment {
                value.slots.initialize(b);
            }
        }
        b.store(self.counter, b.constant(0));
    }

    pub(crate) fn initialize_phis(&self, b: &Emit<'a>) {
        for slots in &self.phi_slots {
            slots.initialize(b);
        }
    }

    pub(crate) fn round(&self, b: &Emit<'a>, number: Def<'a>) -> Round<'a> {
        let tid = b.local_index();
        let index = b.add(b.mul_imm(number, HARDWARE.into()), tid);
        Round {
            number,
            index,
            local: None,
            global: None,
        }
    }

    pub(crate) fn guard(&self, b: &Emit<'a>, round: &Round<'a>) -> Option<Def<'a>> {
        (!self.count.is_multiple_of(HARDWARE)).then(|| b.lt(round.index, self.count.into()))
    }

    pub(crate) fn pieces<'b>(
        &self,
        list: &'b List<'a>,
        pieces: &mut Vec<Piece<'b, 'a>>,
    ) -> Option<()> {
        let mut items = list.items.as_slice();
        while let Some((first, rest)) = items.split_first() {
            let segment = self.placement.get(first.site);
            if segment == 0 {
                if matches!(first.kind, Kind::If | Kind::Flush) {
                    pieces.try_reserve(1).ok()?;
                    pieces.push(Piece::Collective(first.site));
                }
                for child in &first.children {
                    self.pieces(child, pieces)?;
                }
                items = rest;
            } else {
                let n = items
                    .iter()
                    .take_while(|item| self.placement.get(item.site) == segment)
                    .count();
                pieces.try_reserve(1).ok()?;
                pieces.push(Piece::Segment(segment, &items[..n]));
                items = &items[n..];
            }
        }
        Some(())
    }
}

// Scan template barriers before scheduling. The separate post-LCSSA scan
// reports divergent exits, including loops below branches and other loops.
#[derive(Default)]
pub(crate) struct Control {
    pub(crate) barrier: bool,
    pub(crate) in_loop: bool,
    pub(crate) bad_jump: bool,
    pub(crate) uneven: bool,
}

impl Control {
    fn include(&mut self, child: Self) {
        self.barrier |= child.barrier;
        self.in_loop |= child.in_loop;
        self.bad_jump |= child.bad_jump;
        self.uneven |= child.uneven;
    }
}

// A jump ends a basic block. Only the last block in each arm determines
// whether a branch containing a collective has a terminating jump.
pub(crate) fn control<'a>(
    ops: &Graph<'a>,
    parent: Option<Flow<'a>>,
    alternate: bool,
) -> (Control, bool) {
    let mut result = Control::default();
    let mut ends_in_jump = false;
    for (site, kind) in ops.walk(parent, alternate) {
        ends_in_jump = kind.jump();
        match kind {
            Kind::If => {
                let (left, left_jump) = control(ops, site.flow(), false);
                let (right, right_jump) = control(ops, site.flow(), true);
                result.bad_jump |= (left.barrier || right.barrier) && (left_jump || right_jump);
                result.include(left);
                result.include(right);
            }
            Kind::UnevenLoop => {
                result.uneven = true;
                break;
            }
            Kind::Loop => {
                let (child, _) = control(ops, site.flow(), false);
                result.in_loop |= child.barrier;
                result.include(child);
            }
            _ => result.barrier |= kind.collective(),
        }
    }
    (result, ends_in_jump)
}
