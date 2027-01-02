//! Revisit the reinserted range in shader order. All uses of a virtual
//! invocation ID in that range share the same vector computed at its top.
use super::{Def, Emit, Flow, Transform};

#[derive(Default)]
struct Invocation<'a> {
    local: Option<Def<'a>>,
    global: Option<Def<'a>>,
}

impl<'a> Invocation<'a> {
    fn system_value(
        &mut self,
        name: &[u8],
        b: &Emit<'a>,
        index: Def<'a>,
        count: u32,
        [x, y, z]: [u32; 3],
    ) -> Option<Def<'a>> {
        let extent = || b.extent(x as i32, y as i32, z as i32);
        Some(match name {
            b"load_local_invocation_index" => b.copy(index),
            b"load_subgroup_id" => b.shr(index, 4),
            b"load_num_subgroups" => b.constant(count.div_ceil(16) as i32),
            b"load_workgroup_size" => extent(),
            b"load_local_invocation_id" | b"load_global_invocation_id" => {
                let local = *self.local.get_or_insert_with(|| {
                    let vx = b.rem(index, x.into());
                    let q = b.div(index, x.into());
                    let vy = if y > 1 {
                        b.rem(q, y.into())
                    } else {
                        b.constant(0)
                    };
                    let vz = if z > 1 {
                        b.div(q, y.into())
                    } else {
                        b.constant(0)
                    };
                    b.vec3(vx, vy, vz)
                });
                if name == b"load_local_invocation_id" {
                    local
                } else {
                    *self
                        .global
                        .get_or_insert_with(|| b.add(b.mul(b.group_id(), extent()), local))
                }
            }
            _ => return None,
        })
    }
}

impl<'a> Transform<'a> {
    pub(super) fn rewrite_intrinsics(
        &mut self,
        body: Flow<'a>,
        id: u32,
        k: Def<'a>,
        index: Def<'a>,
        top: Emit<'a>,
    ) {
        let mut invocation = Invocation::default();
        let mut sites = Vec::new();
        self.graph.flatten(Some(body), false, &mut sites);
        for (site, fields) in sites {
            if self.segment(site) != id || fields.ty != 4 {
                continue;
            }
            let instr = site.instr().expect("intrinsic instruction");
            let name = fields.intrinsic();
            let replacement = if matches!(name, b"load_deref" | b"store_deref") {
                let Some(var) = self.graph.deref(instr) else {
                    continue;
                };
                let Some((_, slots)) = self.phis.iter().find(|(v, _)| *v == var) else {
                    continue;
                };
                let b = self.graph.before(site);
                if name == b"store_deref" {
                    slots.store(&b, k, self.graph.operands(site)[1].def);
                    // SAFETY: This linked store has no result. All uses
                    // of its operands have been emitted and the snapshot
                    // visits this instruction only once.
                    unsafe { (self.graph.read.0.remove)(instr) };
                    continue;
                }
                slots.load(&b, k)
            } else {
                let Some(value) =
                    invocation.system_value(name, &top, index, self.count, self.local)
                else {
                    continue;
                };
                value
            };
            let old = self.graph.def(instr).expect("intrinsic result");
            let bits = self.graph.shape(old).bits;
            let value = if self.graph.shape(replacement).bits != bits {
                self.graph.before(site).convert(replacement, bits)
            } else {
                replacement
            };
            if let Some(slot) = self.demoted.remove(&old) {
                self.values[slot].def = value;
                self.demoted.insert(value, slot);
            }
            // SAFETY: The replacement dominates the old intrinsic, and
            // Mesa checks that both linked results have the same type.
            // No later step reads the old instruction or its definition.
            unsafe { (self.graph.read.0.replace)(old, value) };
        }
    }
}
