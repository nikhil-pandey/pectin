//! Independent structured and unstructured control flow for the AIR math reference.
use super::{Builder, Def, Pred, nir_pop_if, nir_pop_loop, nir_push_if, nir_push_loop, null_mut};

pub(super) fn conditional<'a>(b: Builder<'a>, cond: Pred<'a>, body: impl FnOnce()) {
    assert_eq!(cond.components(), 1);
    // SAFETY: Both blocks belong to this builder. The body emits only balanced
    // constructs without a terminator. Mesa maintains the structured stack.
    unsafe {
        if b.structured() {
            nir_push_if(b, cond);
            body();
            nir_pop_if(b, null_mut());
        } else {
            let then_block = b.append_block();
            let join = b.append_block();
            b.goto_if(then_block, cond, join);
            b.begin_block(then_block);
            body();
            b.goto(join);
            b.begin_block(join);
        }
    }
}

pub(super) fn repeat<'a>(
    b: Builder<'a>,
    test: impl FnOnce() -> (Pred<'a>, Def<'a>),
    body: impl FnOnce(Def<'a>),
) {
    // SAFETY: The test and body use this live shader. A structured loop is
    // popped after its single break. All goto destinations are fresh blocks
    // of the active implementation, in the same order as the Mesa reference.
    unsafe {
        if b.structured() {
            nir_push_loop(b);
            let (done, value) = test();
            assert_eq!(done.components(), 1);
            b.break_if(done);
            body(value);
            nir_pop_loop(b, null_mut());
        } else {
            let head = b.append_block();
            b.goto(head);
            b.begin_block(head);
            let (done, value) = test();
            assert_eq!(done.components(), 1);
            let next = b.append_block();
            let exit = b.append_block();
            b.goto_if(exit, done, next);
            b.begin_block(next);
            body(value);
            b.goto(head);
            b.begin_block(exit);
        }
    }
}
