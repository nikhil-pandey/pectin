//! Unroll innermost loops that index a private array. Constant indices
//! allow matrix accumulators to become SSA values instead of branch trees.
#![forbid(unsafe_code)]

use crate::nir::passes::{List, Node, Pass, Shader};

#[derive(Default)]
struct Facts {
    loops: bool,
    indexed: bool,
    eligible: bool,
}

impl Facts {
    fn include(&mut self, child: Self) {
        self.loops |= child.loops;
        self.indexed |= child.indexed;
        self.eligible |= child.eligible;
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Inspect,
    Mark,
    Reset,
}

fn visit(list: List<'_>, mode: Mode) -> Facts {
    let mut facts = Facts::default();
    for node in list {
        match node {
            Node::Block => {}
            Node::IndexedArray => facts.indexed = true,
            Node::Branch(left, right) => {
                facts.include(visit(left, mode));
                facts.include(visit(right, mode));
            }
            Node::Loop(handle, body) => {
                let child = visit(body, mode);
                let eligible = !child.loops && child.indexed;
                match mode {
                    Mode::Inspect => {}
                    Mode::Mark => handle.allow_unroll(eligible),
                    Mode::Reset => handle.allow_unroll(true),
                }
                facts.include(child);
                facts.loops = true;
                facts.eligible |= eligible;
            }
        }
    }
    facts
}

pub(crate) fn needed(shader: &Shader) -> bool {
    // The initial cleanup can remove inner loops. Check the two facts
    // independently here and decide eligibility after cleanup.
    let facts = visit(shader.body(), Mode::Inspect);
    facts.loops && facts.indexed
}

pub(crate) fn run(shader: &mut Shader) {
    use Pass::*;
    for _ in 0..8 {
        for pass in [Ssa, Scalar, Copy, Fold, Algebraic, Fold, Cse, Dce] {
            shader.optimize(pass);
        }
        if !visit(shader.body(), Mode::Mark).eligible || !shader.optimize(Unroll) {
            break;
        }
    }
    visit(shader.body(), Mode::Reset);
}
