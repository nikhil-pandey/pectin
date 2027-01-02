//! The workgroup transformation from tests/graphics/coarsen_reference.inc
//! at b2dfc3e7. Walk Mesa's live lists for each phase, independently of the
//! production pass's control-flow model and edit plan.
mod emit;
mod intrinsics;
mod prepare;
mod slots;

use super::flow::Barriers;
use crate::coarsen_ffi::{Ctx, Def, Emit, Fields, Flow, Graph, Name, Ops, Read, Shape, Site, Var};
use crate::compiler::variant::CleanupPass;
use slots::{Slots, Value};
use std::collections::HashMap;

struct Transform<'a> {
    graph: Graph<'a>,
    local: [u32; 3],
    count: u32,
    rounds: u32,
    counter: Var<'a>,
    segments: HashMap<Site<'a>, u32>,
    next_segment: u32,
    phis: Vec<(Var<'a>, Slots<'a>)>,
    values: Vec<Value<'a>>,
    // Keep insertion order in values, including when a rewrite changes
    // the key or growing the vector moves the existing entries.
    demoted: HashMap<Def<'a>, usize>,
}

impl Fields {
    fn hoistable(&self) -> bool {
        matches!(self.ty, 5 | 7)
            || matches!(
                self.intrinsic(),
                b"load_workgroup_id" | b"load_num_workgroups"
            )
    }
}

impl<'a> Graph<'a> {
    fn flatten(
        &self,
        parent: Option<Flow<'a>>,
        alternate: bool,
        result: &mut Vec<(Site<'a>, Fields)>,
    ) {
        for (site, fields) in self.sites(parent, alternate) {
            let branch = fields.ty == 1;
            result.push((site, fields));
            if let Some(node) = site.flow() {
                self.flatten(Some(node), false, result);
                if branch {
                    self.flatten(Some(node), true, result);
                }
            }
        }
    }

    fn has_barrier(&self, node: Flow<'a>, alternate: bool) -> bool {
        self.barriers(Some(node), alternate, false, &mut Barriers::default())
    }
}

impl<'a> Transform<'a> {
    fn segment(&self, site: Site<'a>) -> u32 {
        self.segments.get(&site).copied().unwrap_or(0)
    }

    fn apply(mut self) -> Option<()> {
        self.lower_phis(None, false, false)?;
        self.graph.split_prefixes(None, false);
        self.graph.hoist();
        self.assign(None, false, false);
        self.find_values()?;
        self.wrap(None, false);

        let ops = self.graph.read.0;
        // SAFETY: Every extracted list has been returned. The shader
        // and all its locals are still owned by this transformation.
        let builder = unsafe { (ops.at_entry)(self.graph.ctx) }.expect("workgroup entry cursor");
        let entry = Emit { ops, builder };
        for (_, slots) in &self.phis {
            slots.initialize(&entry);
        }
        Some(())
    }
}

/// # Safety
/// Borrow the original shader and its Mesa operations exclusively. Cleanup
/// must visit that shader and may invalidate all previous graph handles.
pub(in crate::coarsen_ffi) unsafe fn run<'a>(
    ops: &'a Ops<'a>,
    ctx: Ctx<'a>,
    local: [u32; 3],
    mut cleanup: impl FnMut(CleanupPass) -> bool,
) -> bool {
    use CleanupPass::{DeadCode, LowerVarsToSsa, RemoveDeadVariables};
    let count = local[0].wrapping_mul(local[1]).wrapping_mul(local[2]);
    if count <= 256 || count > 1024 {
        return false;
    }
    cleanup(LowerVarsToSsa);
    cleanup(RemoveDeadVariables);
    // SAFETY: No handles to the shader survived the initial cleanup.
    if !unsafe { (ops.prepare)(ctx) } {
        return false;
    }
    let graph = Graph {
        read: Read(ops),
        ctx,
    };
    let counter = graph.variable(
        Shape {
            components: 1,
            bits: 32,
        },
        Name::Counter,
    );
    let transform = Transform {
        graph,
        local,
        count,
        rounds: count.div_ceil(256),
        counter,
        segments: HashMap::new(),
        next_segment: 0,
        phis: Vec::new(),
        values: Vec::new(),
        demoted: HashMap::new(),
    };
    if transform.apply().is_none() {
        return false;
    }
    // SAFETY: apply consumed the graph and all handles before the
    // metadata invalidation and the five original cleanup passes.
    unsafe { (ops.finish)(ctx) };
    cleanup(DeadCode);
    cleanup(RemoveDeadVariables);
    cleanup(LowerVarsToSsa);
    cleanup(DeadCode);
    cleanup(RemoveDeadVariables);
    true
}
