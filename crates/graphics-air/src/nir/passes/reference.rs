//! Original private-array traversal from tests/graphics/unroll_reference.inc.
//! Keep the two independent searches and the separate loop-marking walk.
#![forbid(unsafe_code)]

use super::{List, Node, Pass, Shader};

fn indexes_array(mut list: List<'_>) -> bool {
    list.any(|node| match node {
        Node::IndexedArray => true,
        Node::Branch(left, right) => indexes_array(left) || indexes_array(right),
        Node::Loop(_, body) => indexes_array(body),
        Node::Block => false,
    })
}

fn has_loop(mut list: List<'_>) -> bool {
    list.any(|node| match node {
        Node::Loop(..) => true,
        Node::Branch(left, right) => has_loop(left) || has_loop(right),
        Node::Block | Node::IndexedArray => false,
    })
}

fn mark(list: List<'_>, reset: bool) -> bool {
    let mut any = false;
    for node in list {
        match node {
            Node::Branch(left, right) => {
                any |= mark(left, reset);
                any |= mark(right, reset);
            }
            Node::Loop(handle, body) => {
                let eligible = !has_loop(body) && indexes_array(body);
                handle.allow_unroll(eligible || reset);
                any |= eligible;
                any |= mark(body, reset);
            }
            Node::Block | Node::IndexedArray => {}
        }
    }
    any
}

pub(super) fn run(shader: &mut Shader, mut limit: impl FnMut(Option<u32>)) {
    if !has_loop(shader.body()) || !indexes_array(shader.body()) {
        return;
    }
    // The reference installs one copy for the entire sequence. Production
    // borrows its own copy for each individual Mesa pass.
    limit(Some(64));
    for _ in 0..8 {
        shader.optimize(Pass::Ssa);
        shader.optimize(Pass::Scalar);
        shader.optimize(Pass::Copy);
        shader.optimize(Pass::Fold);
        shader.optimize(Pass::Algebraic);
        shader.optimize(Pass::Fold);
        shader.optimize(Pass::Cse);
        shader.optimize(Pass::Dce);
        if !mark(shader.body(), false) || !shader.optimize(Pass::Unroll) {
            break;
        }
    }
    mark(shader.body(), true);
    limit(None);
}
