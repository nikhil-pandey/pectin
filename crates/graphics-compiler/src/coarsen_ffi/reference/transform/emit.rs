//! Wrap the original ranges in virtual-invocation loops. Keep the
//! barrier-containing branches, loops and parallel stores outside them.
use super::{Def, Emit, Flow, Graph, Site, Transform};
use crate::coarsen_ffi::Edge;
use core::marker::PhantomData;

enum Piece<'a> {
    Range {
        id: u32,
        first: Site<'a>,
        last: Site<'a>,
    },
    Flush(Site<'a>),
    Branch(Flow<'a>),
    Loop(Flow<'a>),
}

impl<'a> Graph<'a> {
    pub(super) fn before(&self, site: Site<'a>) -> Emit<'a> {
        let ops = self.read.0;
        // SAFETY: The site is linked in this graph. The temporary cursor
        // is consumed before the next insertion site is selected.
        let builder = unsafe { (ops.at_site)(self.ctx, site) }.expect("workgroup insertion cursor");
        Emit { ops, builder }
    }

    fn rewrite(&self, edge: Edge<'a>, value: Def<'a>) {
        // SAFETY: Each source comes from the current operand or use list
        // and is rewritten once. Mesa checks the linked producer and type.
        unsafe { (self.read.0.rewrite)(edge.src, value) };
    }
}

impl<'a> Transform<'a> {
    // Collect all endpoints before splitting or merging any of the blocks.
    fn pieces(&self, parent: Option<Flow<'a>>, alternate: bool) -> Vec<Piece<'a>> {
        let mut result = Vec::new();
        let mut range = None;
        for (site, fields) in self.graph.sites(parent, alternate) {
            if site.instr().is_some() && fields.hoistable() {
                continue;
            }
            let id = self.segment(site);
            if id != 0 {
                if let Some(Piece::Range { last, .. }) = &mut range {
                    *last = site;
                } else {
                    range = Some(Piece::Range {
                        id,
                        first: site,
                        last: site,
                    });
                }
                continue;
            }
            result.extend(range.take());
            if let Some(node) = site.flow() {
                result.push(if fields.ty == 1 {
                    Piece::Branch(node)
                } else {
                    Piece::Loop(node)
                });
            } else if fields.parallel_flush() {
                result.push(Piece::Flush(site));
            }
        }
        result.extend(range);
        result
    }

    fn use_first_round(&self, site: Site<'a>) {
        for edge in self.graph.operands(site) {
            if let Some(&index) = self.demoted.get(&edge.def) {
                let value = &self.values[index];
                let b = self.graph.before(site);
                let loaded = value.unpack(&b, value.slots.first(&b));
                self.graph.rewrite(edge, loaded);
            }
        }
    }

    pub(super) fn wrap(&mut self, parent: Option<Flow<'a>>, alternate: bool) {
        for piece in self.pieces(parent, alternate) {
            match piece {
                Piece::Range { id, first, last } => self.wrap_range(id, first, last),
                Piece::Flush(site) => self.use_first_round(site),
                Piece::Branch(node) => {
                    self.use_first_round(Site::control(node));
                    self.wrap(Some(node), false);
                    self.wrap(Some(node), true);
                }
                Piece::Loop(node) => self.wrap(Some(node), false),
            }
        }
    }

    fn load_inputs(&self, id: u32, b: &Emit<'a>, k: Def<'a>) {
        for value in &self.values {
            if value.segment == id {
                continue;
            }
            let uses = self.graph.uses(value.def);
            if !uses.iter().any(|edge| self.segment(edge.site) == id) {
                continue;
            }
            let loaded = value.unpack(b, value.slots.load(b, k));
            for edge in uses {
                if self.segment(edge.site) == id {
                    self.graph.rewrite(edge, loaded);
                }
            }
        }
    }

    fn store_outputs(&self, id: u32, k: Def<'a>) {
        let ops = self.graph.read.0;
        for value in &self.values {
            if value.segment != id {
                continue;
            }
            // SAFETY: The range is reattached and every replaced definition
            // now names its live producer. Mesa accounts for adjacent phis.
            let builder = unsafe { (ops.after_def)(self.graph.ctx, value.def) }
                .expect("workgroup output cursor");
            let b = Emit { ops, builder };
            value.slots.store(&b, k, value.pack(&b));
        }
    }

    fn wrap_range(&mut self, id: u32, first: Site<'a>, last: Site<'a>) {
        let ops = self.graph.read.0;
        let ctx = self.graph.ctx;
        // SAFETY: Each disjoint range in this list is consumed once. Mesa
        // checks the endpoints and rejects a second pending extraction.
        let builder = unsafe { (ops.extract)(ctx, first, last) }.expect("workgroup range");
        let b = Emit { ops, builder };
        for value in &self.values {
            if value.segment == id {
                value.slots.initialize(&b);
            }
        }
        b.store(self.counter, b.constant(0));
        // SAFETY: This is the extraction gap. Nest the break test in the
        // new loop and retain the enclosing builder for the entire range.
        let (lp, k) = unsafe {
            let lp = (ops.push_loop)(builder).expect("round loop");
            let k = b.load(self.counter);
            let exit = (ops.push_if)(builder, b.ge(k, self.rounds.into())).expect("round exit");
            (ops.break_loop)(builder);
            (ops.pop_if)(builder, exit);
            (lp, k)
        };

        let hardware = b.local_index();
        let index = b.add(b.mul_imm(k, 256), hardware);
        let guard = (!self.count.is_multiple_of(256)).then(|| {
            // SAFETY: The exit test closed in the same loop body. The
            // predicate and index both dominate this insertion point.
            unsafe { (ops.push_if)(builder, b.lt(index, self.count.into())) }
                .expect("partial round")
        });
        self.load_inputs(id, &b, k);
        // SAFETY: Exactly one extraction is pending. The guard, if
        // present, is the innermost open branch at the insertion cursor.
        let top = unsafe { (ops.reinsert)(ctx, guard, index) }.expect("round entry");
        // Both Mesa structs start with their cf_node, checked in compiler_abi.c.
        let body = Flow(guard.map_or(lp.0, |branch| branch.0), PhantomData);
        self.rewrite_intrinsics(body, id, k, index, Emit { ops, builder: top });
        self.store_outputs(id, k);
        // SAFETY: The top and scratch cursors are no longer used. Pop the
        // matching guard and loop on the original builder in reverse order.
        unsafe {
            if let Some(branch) = guard {
                (ops.pop_if)(builder, branch);
            }
            b.store(self.counter, b.add_imm(k, 1));
            (ops.pop_loop)(builder, lp);
        }
    }
}
