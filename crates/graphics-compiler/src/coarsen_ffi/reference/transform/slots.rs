//! Preserve live SSA values across virtual rounds and workgroup barriers.
use super::{Def, Emit, Graph, Name, Shape, Transform, Var};
use crate::coarsen_ffi::reference::uniform;

pub(super) struct Slots<'a> {
    vars: Vec<Var<'a>>,
    shape: Shape,
}

impl<'a> Slots<'a> {
    pub(super) fn new(graph: &Graph<'a>, shape: Shape, count: u32, name: Name) -> Self {
        let vars = (0..count).map(|_| graph.variable(shape, name)).collect();
        Self { vars, shape }
    }

    pub(super) fn initialize(&self, b: &Emit<'a>) {
        let undef = b.undef(self.shape);
        for &var in &self.vars {
            b.store(var, undef);
        }
    }

    pub(super) fn first(&self, b: &Emit<'a>) -> Def<'a> {
        b.load(self.vars[0])
    }

    pub(super) fn load(&self, b: &Emit<'a>, k: Def<'a>) -> Def<'a> {
        let (&last, rest) = self.vars.split_last().unwrap();
        let mut result = b.load(last);
        for (index, &var) in rest.iter().enumerate().rev() {
            result = b.select(b.eq(k, index as u64), b.load(var), result);
        }
        result
    }

    pub(super) fn store(&self, b: &Emit<'a>, k: Def<'a>, value: Def<'a>) {
        if let [var] = self.vars[..] {
            b.store(var, value);
            return;
        }
        for (index, &var) in self.vars.iter().enumerate() {
            let old = b.load(var);
            b.store(var, b.select(b.eq(k, index as u64), value, old));
        }
    }
}

pub(super) struct Value<'a> {
    pub(super) def: Def<'a>,
    pub(super) segment: u32,
    pub(super) slots: Slots<'a>,
    packed: bool,
}

impl<'a> Value<'a> {
    pub(super) fn pack(&self, b: &Emit<'a>) -> Def<'a> {
        let value = self.def;
        if !self.packed {
            return value;
        }
        let first = b.pack(b.channel(value, 0), b.channel(value, 1));
        if self.slots.shape.components == 1 {
            return first;
        }
        let second = b.pack(b.channel(value, 2), b.channel(value, 3));
        b.vec2(first, second)
    }

    pub(super) fn unpack(&self, b: &Emit<'a>, raw: Def<'a>) -> Def<'a> {
        if !self.packed {
            return raw;
        }
        let first = b.channel(raw, 0);
        let x = b.low(first);
        let y = b.high(first);
        if self.slots.shape.components == 1 {
            return b.vec2(x, y);
        }
        let second = b.channel(raw, 1);
        b.vec4(x, y, b.low(second), b.high(second))
    }
}

impl Transform<'_> {
    pub(super) fn find_values(&mut self) -> Option<()> {
        let mut sites = Vec::new();
        self.graph.flatten(None, false, &mut sites);
        for (site, _) in sites {
            let Some(def) = site.instr().and_then(|instr| self.graph.def(instr)) else {
                continue;
            };
            let segment = self.segment(site);
            if segment == 0
                || self
                    .graph
                    .uses(def)
                    .iter()
                    .all(|edge| self.segment(edge.site) == segment)
            {
                continue;
            }

            if self.values.len() == self.values.capacity() {
                self.values
                    .try_reserve_exact(self.values.len().max(32))
                    .ok()?;
            }
            let count = if uniform(self.graph.read(), def, 0) {
                1
            } else {
                self.rounds
            };
            let mut shape = self.graph.shape(def);
            let packed = shape.bits == 16 && matches!(shape.components, 2 | 4);
            if packed {
                shape.bits = 32;
                shape.components /= 2;
            }
            let slots = Slots::new(&self.graph, shape, count, Name::Slot);
            self.demoted.insert(def, self.values.len());
            self.values.push(Value {
                def,
                segment,
                slots,
                packed,
            });
        }
        Some(())
    }
}
