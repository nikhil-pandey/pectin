//! Prepare the live control-flow graph, then number its barrier-free runs.
use super::{Fields, Flow, Graph, Name, Site, Slots, Transform};
use std::collections::HashSet;

impl<'a> Graph<'a> {
    // A jump inside a nested loop cannot exit the loop being examined.
    fn jumps(&self, parent: Flow<'a>, alternate: bool) -> bool {
        self.sites(Some(parent), alternate)
            .into_iter()
            .any(|(site, fields)| match site.flow() {
                None => fields.ty == 6,
                Some(node) if fields.ty == 1 => self.jumps(node, false) || self.jumps(node, true),
                _ => false,
            })
    }

    // All invocations must take the same exit from a loop with a barrier.
    fn synchronized(&self, node: Flow<'a>, branch: bool, barrier_loop: bool) -> bool {
        self.has_barrier(node, false)
            || (branch
                && (self.has_barrier(node, true)
                    || (barrier_loop && (self.jumps(node, false) || self.jumps(node, true)))))
    }

    fn children(&self, node: Flow<'a>, branch: bool) -> Vec<(Site<'a>, Fields)> {
        let mut result = Vec::new();
        self.flatten(Some(node), false, &mut result);
        if branch {
            self.flatten(Some(node), true, &mut result);
        }
        result
    }

    // A leading run can move to its own copy of the conditional only when
    // it leaves no uses in the tail, including uses as if conditions.
    fn split_point(&self, node: Flow<'a>) -> Option<Site<'a>> {
        if !self.sites(Some(node), true).is_empty() || !self.has_barrier(node, false) {
            return None;
        }
        let mut prefix = HashSet::new();
        let mut stop = None;
        for (site, fields) in self.sites(Some(node), false) {
            if let Some(child) = site.flow() {
                let branch = fields.ty == 1;
                if self.synchronized(child, branch, false) {
                    stop = Some(site);
                    break;
                }
                if branch && (self.jumps(child, false) || self.jumps(child, true)) {
                    return None;
                }
                prefix.extend(self.children(child, branch).into_iter().map(|(s, _)| s));
            } else if fields.collective() {
                stop = Some(site);
                break;
            } else if matches!(fields.ty, 6 | 8) {
                return None;
            }
            prefix.insert(site);
        }

        if prefix.is_empty() {
            return None;
        }
        for site in &prefix {
            if let Some(def) = site.instr().and_then(|instr| self.def(instr))
                && self
                    .uses(def)
                    .iter()
                    .any(|edge| !prefix.contains(&edge.site))
            {
                return None;
            }
        }
        stop
    }

    pub(super) fn split_prefixes(&self, parent: Option<Flow<'a>>, alternate: bool) {
        for (site, fields) in self.sites(parent, alternate) {
            let Some(node) = site.flow().filter(|_| fields.ty == 1) else {
                continue;
            };
            self.split_prefixes(Some(node), false);
            self.split_prefixes(Some(node), true);
            if let Some(stop) = self.split_point(node) {
                // SAFETY: The cursor has expired and stop is the first
                // collective in this attached if's nonempty then list.
                unsafe { (self.read.0.split)(node, stop) }.expect("split prefix");
            }
        }
    }

    pub(super) fn hoist(&self) {
        let mut sites = Vec::new();
        self.flatten(None, false, &mut sites);
        for (site, fields) in sites {
            if let Some(instr) = site.instr().filter(|_| fields.hoistable()) {
                // SAFETY: Moves keep every instruction linked. The native
                // operation checks the kind before moving to the entry.
                unsafe { (self.read.0.hoist)(self.ctx, instr) };
            }
        }
    }
}

impl<'a> Transform<'a> {
    fn lower_block(&mut self, node: Flow<'a>, header: bool) -> Option<()> {
        let ops = self.graph.read.0;
        let ctx = self.graph.ctx;
        // SAFETY: Only a loop requests its header. The node stays linked,
        // and each lowering consumes exactly the current leading phi.
        unsafe { (ops.phis)(ctx, node, header) };
        // SAFETY: The selected block remains current until this loop exits.
        while let Some(def) = unsafe { (ops.first_phi)(ctx) } {
            if self.phis.len() == self.phis.capacity() {
                self.phis.try_reserve_exact(self.phis.len().max(16)).ok()?;
            }
            let shape = self.graph.shape(def);
            let var = self.graph.variable(shape, Name::Phi);
            let slots = Slots::new(&self.graph, shape, self.rounds, Name::PhiSlot);
            self.phis.push((var, slots));
            // SAFETY: The new temporary has this phi's exact shape. No
            // other edit has moved the cursor or replaced its definition.
            unsafe { (ops.lower_phi)(ctx, var) };
        }
        Some(())
    }

    pub(super) fn lower_phis(
        &mut self,
        parent: Option<Flow<'a>>,
        alternate: bool,
        barrier_loop: bool,
    ) -> Option<()> {
        for (site, fields) in self.graph.sites(parent, alternate) {
            let Some(node) = site.flow() else { continue };
            let branch = fields.ty == 1;
            if !self.graph.synchronized(node, branch, barrier_loop) {
                continue;
            }
            if branch {
                self.lower_phis(Some(node), false, barrier_loop)?;
                self.lower_phis(Some(node), true, barrier_loop)?;
            } else {
                self.lower_phis(Some(node), false, true)?;
                self.lower_block(node, true)?;
            }
            self.lower_block(node, false)?;
        }
        Some(())
    }

    pub(super) fn assign(&mut self, parent: Option<Flow<'a>>, alternate: bool, barrier_loop: bool) {
        let mut current = 0;
        for (site, fields) in self.graph.sites(parent, alternate) {
            if let Some(node) = site.flow() {
                let branch = fields.ty == 1;
                if self.graph.synchronized(node, branch, barrier_loop) {
                    current = 0;
                    self.assign(Some(node), false, !branch || barrier_loop);
                    if branch {
                        self.assign(Some(node), true, barrier_loop);
                    }
                    continue;
                }
            } else if fields.hoistable() {
                continue;
            } else if fields.collective() || fields.ty == 6 {
                current = 0;
                continue;
            } else if current == 0
                && (fields.ty == 0
                    || matches!(fields.intrinsic(), b"load_ubo" | b"load_workgroup_size"))
                && self
                    .graph
                    .operands(site)
                    .iter()
                    .all(|edge| self.segment(edge.site) == 0)
            {
                continue;
            }
            if current == 0 {
                self.next_segment += 1;
                current = self.next_segment;
            }
            self.segments.insert(site, current);
            if let Some(node) = site.flow() {
                for (child, fields) in self.graph.children(node, fields.ty == 1) {
                    if child.instr().is_some() || fields.ty == 1 {
                        self.segments.insert(child, current);
                    }
                }
            }
        }
    }
}
