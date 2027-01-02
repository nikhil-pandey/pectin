//! Mesa arithmetic and control-flow builders for AIR lowering.

use super::{Builder, Def, Pred};
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::ptr::null_mut;

pub(crate) const MAX_COMPONENTS: usize = 16;

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Local<'a>(*mut c_void, PhantomData<fn(&'a ()) -> &'a ()>);

impl Local<'_> {
    pub(super) fn optional(self) -> Option<Self> {
        (!self.0.is_null()).then_some(self)
    }

    pub(crate) fn as_ptr(self) -> *mut c_void {
        self.0
    }
}

#[repr(u32)]
pub(crate) enum LocalType {
    Uint = 0,
    Int = 1,
    Float = 2,
    Float16 = 3,
    Uint8 = 8,
    Uint16 = 10,
    Uint64 = 12,
    Bool = 14,
}

pub(super) fn int_width(bits: u32) -> bool {
    matches!(bits, 1 | 8 | 16 | 32 | 64)
}

inline! {
    imm_int(value: i32) -> Def;
    imm_int_n => imm_intN_t(value: u64, bits: u32) -> Def where assert!(int_width(bits));
    b2i => b2iN(x: Pred<'a>, bits: u32) -> Def where assert!(int_width(bits));
    i2i => i2iN(x: Def<'a>, bits: u32) -> Def where assert!(int_width(bits) && int_width(x.bits()));
    u2u => u2uN(x: Def<'a>, bits: u32) -> Def where assert!(int_width(bits) && int_width(x.bits()));
    i2i32(x: Def<'a>) -> Def;
    u2u32(x: Def<'a>) -> Def;
    f2f16(x: Def<'a>) -> Def;
    f2f32(x: Def<'a>) -> Def;
    fadd_imm(x: Def<'a>, value: f64) -> Def where assert!(x.float_width());
    fsub_imm(value: f64, x: Def<'a>) -> Def where assert!(x.float_width());
    ilt_imm(x: Def<'a>, value: u64) -> Pred;
    ine_imm(x: Def<'a>, value: u64) -> Pred;
    ior_imm(x: Def<'a>, value: u64) -> Def;
    ishr_imm(x: Def<'a>, shift: u32) -> Def;
    pred_channel => channel(x: Pred<'a>, index: u32) -> Pred where assert!(index < x.components());
    load => load_var(var: Local<'a>) -> Def;
}

alu! { nir_build_alu1,
    b2i32(x: Pred<'a>) -> Def;
    f2i32(x: Def<'a>) -> Def;
    f2i64(x: Def<'a>) -> Def;
    f2u32(x: Def<'a>) -> Def;
    f2u64(x: Def<'a>) -> Def;
    fabs(x: Def<'a>) -> Def;
    fceil(x: Def<'a>) -> Def;
    fexp2(x: Def<'a>) -> Def;
    ffloor(x: Def<'a>) -> Def;
    flog2(x: Def<'a>) -> Def;
    fneg(x: Def<'a>) -> Def;
    frcp(x: Def<'a>) -> Def;
    fround_even(x: Def<'a>) -> Def;
    fsign(x: Def<'a>) -> Def;
    fsin(x: Def<'a>) -> Def;
    fsqrt(x: Def<'a>) -> Def;
    iabs(x: Def<'a>) -> Def;
    ineg(x: Def<'a>) -> Def;
    ufind_msb(x: Def<'a>) -> Def;
    bit_not => inot(x: Def<'a>) -> Def;
}

alu! { nir_build_alu2,
    fadd(x: Def<'a>, y: Def<'a>) -> Def;
    fdiv(x: Def<'a>, y: Def<'a>) -> Def;
    feq(x: Def<'a>, y: Def<'a>) -> Pred;
    fge(x: Def<'a>, y: Def<'a>) -> Pred;
    flt(x: Def<'a>, y: Def<'a>) -> Pred;
    fmin(x: Def<'a>, y: Def<'a>) -> Def;
    fneu(x: Def<'a>, y: Def<'a>) -> Pred;
    fsub(x: Def<'a>, y: Def<'a>) -> Def;
    iadd(x: Def<'a>, y: Def<'a>) -> Def;
    ieq(x: Def<'a>, y: Def<'a>) -> Pred;
    ige(x: Def<'a>, y: Def<'a>) -> Pred;
    imax(x: Def<'a>, y: Def<'a>) -> Def;
    imin(x: Def<'a>, y: Def<'a>) -> Def;
    imul(x: Def<'a>, y: Def<'a>) -> Def;
    imul_high(x: Def<'a>, y: Def<'a>) -> Def;
    isub(x: Def<'a>, y: Def<'a>) -> Def;
    ixor(x: Def<'a>, y: Def<'a>) -> Def;
    udiv(x: Def<'a>, y: Def<'a>) -> Def;
    ult(x: Def<'a>, y: Def<'a>) -> Pred;
    umax(x: Def<'a>, y: Def<'a>) -> Def;
    umin(x: Def<'a>, y: Def<'a>) -> Def;
    umul_high(x: Def<'a>, y: Def<'a>) -> Def;
    bit_and => iand(x: Def<'a>, y: Def<'a>) -> Def;
    or => ior(x: Pred<'a>, y: Pred<'a>) -> Pred;
    xor => ixor(x: Pred<'a>, y: Pred<'a>) -> Pred;
    equal_pred => ieq(x: Pred<'a>, y: Pred<'a>) -> Pred;
}

alu! { nir_build_alu3,
    select_pred => bcsel(cond: Pred<'a>, x: Pred<'a>, y: Pred<'a>) -> Pred;
}

// SAFETY: These declarations match air_math_abi.c and Mesa's nir_builder.h.
// Builder, Def, Pred and Local are transparent wrappers for shader-owned pointers.
unsafe extern "C" {
    safe static pectin_air_inline_vec:
        for<'a> unsafe extern "C" fn(Builder<'a>, *const Def<'a>, u32) -> Def<'a>;
    fn pectin_nir_local<'a>(
        b: Builder<'a>,
        kind: LocalType,
        n: u32,
        name: *const c_char,
    ) -> Local<'a>;
    fn pectin_nir_store<'a>(b: Builder<'a>, var: Local<'a>, value: Def<'a>);
    fn pectin_nir_structured(b: Builder<'_>) -> bool;
    fn pectin_nir_append_block(b: Builder<'_>) -> *mut c_void;
    pub(super) fn pectin_nir_goto(b: Builder<'_>, target: *mut c_void);
    pub(super) fn pectin_nir_goto_if<'a>(
        b: Builder<'a>,
        target: *mut c_void,
        cond: Pred<'a>,
        other: *mut c_void,
    );
    pub(super) fn pectin_nir_after_block(b: Builder<'_>, block: *mut c_void);
    fn pectin_nir_break_if<'a>(b: Builder<'a>, done: Pred<'a>);
    fn pectin_nir_atomic_ssa(b: Builder<'_>);
    fn nir_push_if<'a>(b: Builder<'a>, cond: Pred<'a>) -> *mut c_void;
    fn nir_pop_if(b: Builder<'_>, node: *mut c_void);
    fn nir_push_loop(b: Builder<'_>) -> *mut c_void;
    fn nir_pop_loop(b: Builder<'_>, node: *mut c_void);
}

impl Def<'_> {
    pub(super) fn float_width(self) -> bool {
        matches!(self.bits(), 16 | 32 | 64)
    }
}

impl<'a> Builder<'a> {
    pub(crate) fn flt_imm(self, x: Def<'a>, value: f32) -> Pred<'a> {
        self.flt(x, self.imm_float(value))
    }

    pub(crate) fn feq_imm(self, x: Def<'a>, value: f32) -> Pred<'a> {
        self.feq(x, self.imm_float(value))
    }

    pub(crate) fn vector(self, values: &[Def<'a>]) -> Def<'a> {
        assert!(matches!(values.len(), 1..=5 | 8 | 16));
        // SAFETY: nir_vec reads the indicated number of definitions from the
        // slice synchronously. The widths are those of nir_num_components_valid.
        let result = unsafe { pectin_air_inline_vec(self, values.as_ptr(), values.len() as u32) };
        assert!(!result.0.is_null());
        result
    }

    pub(crate) fn local(self, kind: LocalType, n: u32, name: &'static CStr) -> Local<'a> {
        assert!(matches!(n, 1..=4 | 8 | 16));
        // SAFETY: A supported GLSL vector width, valid type index and static
        // name. The shader owns the resulting local for the builder's lifetime.
        let var = unsafe { pectin_nir_local(self, kind, n, name.as_ptr()) };
        assert!(!var.0.is_null());
        var
    }

    pub(crate) fn store(self, var: Local<'a>, value: Def<'a>) {
        // SAFETY: Both the variable and the definition belong to this shader.
        unsafe { pectin_nir_store(self, var, value) }
    }

    pub(crate) fn if_then(self, cond: Pred<'a>, body: impl FnOnce()) {
        assert_eq!(cond.components(), 1);
        // SAFETY: The condition belongs to this builder and is scalar.
        let join = unsafe { if_begin(self, cond) };
        body();
        // SAFETY: Nested control flow closes before returning to this join.
        unsafe { if_end(self, join) };
    }

    pub(crate) fn loop_until(
        self,
        test: impl FnOnce() -> (Pred<'a>, Def<'a>),
        body: impl FnOnce(Def<'a>),
    ) {
        // SAFETY: The builder is live throughout this balanced loop.
        let mut state = unsafe { loop_begin(self) };
        let (done, value) = test();
        assert_eq!(done.components(), 1);
        // SAFETY: This is the only break for this loop and uses its builder.
        unsafe { loop_break_if(self, &mut state, done) };
        body(value);
        // SAFETY: The matching break initialized the exit block.
        unsafe { loop_end(self, &state) };
    }

    // A compare-exchange loop has its test at the end of the body. In an
    // unstructured function the failed comparison jumps directly to the head.
    pub(crate) fn atomic_retry(self, attempt: impl FnOnce() -> Pred<'a>) {
        // SAFETY: The builder owns the active implementation and both new
        // blocks. In structured mode Mesa tracks the loop on its own stack.
        let blocks = unsafe {
            if pectin_nir_structured(self) {
                nir_push_loop(self);
                None
            } else {
                let head = pectin_nir_append_block(self);
                let exit = pectin_nir_append_block(self);
                pectin_nir_goto(self, head);
                pectin_nir_after_block(self, head);
                Some((head, exit))
            }
        };
        let done = attempt();
        assert_eq!(done.components(), 1);
        // SAFETY: Close the same loop with a scalar predicate from this
        // shader. The structured path lowers its local stores before the
        // caller emits a fresh result load, as in the original translator.
        unsafe {
            if let Some((head, exit)) = blocks {
                pectin_nir_goto_if(self, exit, done, head);
                pectin_nir_after_block(self, exit);
            } else {
                pectin_nir_break_if(self, done);
                nir_pop_loop(self, null_mut());
                pectin_nir_atomic_ssa(self);
            }
        }
    }
}

/// # Safety
/// Supply an exclusive builder and a scalar predicate in the same shader.
/// Pair with if_end before leaving the enclosing control flow.
unsafe fn if_begin<'a>(b: Builder<'a>, cond: Pred<'a>) -> *mut c_void {
    // SAFETY: All fresh blocks are appended to this builder's implementation.
    // Structured flow instead uses Mesa's own control-flow stack.
    unsafe {
        if pectin_nir_structured(b) {
            nir_push_if(b, cond);
            return null_mut();
        }
        let body = pectin_nir_append_block(b);
        let join = pectin_nir_append_block(b);
        pectin_nir_goto_if(b, body, cond, join);
        pectin_nir_after_block(b, body);
        join
    }
}

/// # Safety
/// Supply the builder and join from the innermost open if_begin.
unsafe fn if_end(b: Builder<'_>, join: *mut c_void) {
    // SAFETY: Null denotes a structured if. Otherwise join is a live block
    // in this implementation and the body has no terminator yet.
    unsafe {
        if join.is_null() {
            nir_pop_if(b, null_mut());
        } else {
            pectin_nir_goto(b, join);
            pectin_nir_after_block(b, join);
        }
    }
}

struct Loop {
    head: *mut c_void,
    exit: *mut c_void,
}

/// # Safety
/// Supply an exclusive builder and pair this with one break and one end.
unsafe fn loop_begin(b: Builder<'_>) -> Loop {
    // SAFETY: The new head belongs to the current implementation. Structured
    // builders keep the loop on Mesa's own stack.
    let head = unsafe {
        if pectin_nir_structured(b) {
            nir_push_loop(b);
            null_mut()
        } else {
            let head = pectin_nir_append_block(b);
            pectin_nir_goto(b, head);
            pectin_nir_after_block(b, head);
            head
        }
    };
    Loop {
        head,
        exit: null_mut(),
    }
}

/// # Safety
/// Supply the exclusive state from loop_begin exactly once, the same live
/// builder and a scalar predicate from its shader.
unsafe fn loop_break_if<'a>(b: Builder<'a>, state: &mut Loop, done: Pred<'a>) {
    // SAFETY: This loop is open, and the body and exit belong to its builder.
    unsafe {
        if pectin_nir_structured(b) {
            pectin_nir_break_if(b, done);
        } else {
            let body = pectin_nir_append_block(b);
            state.exit = pectin_nir_append_block(b);
            pectin_nir_goto_if(b, state.exit, done, body);
            pectin_nir_after_block(b, body);
        }
    }
}

/// # Safety
/// Supply the builder and state for the innermost open loop after its break.
unsafe fn loop_end(b: Builder<'_>, state: &Loop) {
    // SAFETY: Both unstructured block pointers have been initialized and
    // retained by this implementation, or a structured loop is open.
    unsafe {
        if pectin_nir_structured(b) {
            nir_pop_loop(b, null_mut());
        } else {
            pectin_nir_goto(b, state.head);
            pectin_nir_after_block(b, state.exit);
        }
    }
}

// Direct probes of the arithmetic builders and balanced control-flow operations.
#[cfg(native_math_test)]
mod control;
#[cfg(native_math_test)]
mod reference;
#[cfg(native_math_test)]
mod workload;
