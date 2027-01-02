//! Independent structured and unstructured control flow for the AIR math reference.
use super::{
    Builder, Def, Pred, nir_pop_if, nir_pop_loop, nir_push_if, nir_push_loop, null_mut,
    pectin_nir_after_block, pectin_nir_append_block, pectin_nir_break_if, pectin_nir_goto,
    pectin_nir_goto_if, pectin_nir_structured,
};

pub(super) fn conditional<'a>(b: Builder<'a>, cond: Pred<'a>, body: impl FnOnce()) {
    assert_eq!(cond.components(), 1);
    // SAFETY: Both blocks belong to this builder. The body emits only balanced
    // constructs without a terminator. Mesa maintains the structured stack.
    unsafe {
        if pectin_nir_structured(b) {
            nir_push_if(b, cond);
            body();
            nir_pop_if(b, null_mut());
        } else {
            let then_block = pectin_nir_append_block(b);
            let join = pectin_nir_append_block(b);
            pectin_nir_goto_if(b, then_block, cond, join);
            pectin_nir_after_block(b, then_block);
            body();
            pectin_nir_goto(b, join);
            pectin_nir_after_block(b, join);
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
        if pectin_nir_structured(b) {
            nir_push_loop(b);
            let (done, value) = test();
            assert_eq!(done.components(), 1);
            pectin_nir_break_if(b, done);
            body(value);
            nir_pop_loop(b, null_mut());
        } else {
            let head = pectin_nir_append_block(b);
            pectin_nir_goto(b, head);
            pectin_nir_after_block(b, head);
            let (done, value) = test();
            assert_eq!(done.components(), 1);
            let next = pectin_nir_append_block(b);
            let exit = pectin_nir_append_block(b);
            pectin_nir_goto_if(b, exit, done, next);
            pectin_nir_after_block(b, next);
            body(value);
            pectin_nir_goto(b, head);
            pectin_nir_after_block(b, exit);
        }
    }
}
