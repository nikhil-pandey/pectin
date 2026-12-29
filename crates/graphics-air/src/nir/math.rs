//! Mesa and AIR boundaries for the arithmetic builders in air_math.h.

use super::{Builder, Def, Pred};
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::ptr::null_mut;

pub(crate) const MAX_COMPONENTS: usize = 16;

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Local<'a>(*mut c_void, PhantomData<fn(&'a ()) -> &'a ()>);

impl Local<'_> {
    /// # Safety
    /// Supply a non-null local variable owned by this shader for its lifetime.
    pub(super) unsafe fn from_ptr(ptr: *mut c_void) -> Self {
        Self(ptr, PhantomData)
    }

    pub(super) fn optional(self) -> Option<Self> {
        (!self.0.is_null()).then_some(self)
    }

    pub(crate) fn as_ptr(self) -> *mut c_void {
        self.0
    }
}

#[repr(u32)]
pub(crate) enum LocalType {
    Float,
    Int,
    Uint,
    Bool,
}

pub(super) fn int_width(bits: u32) -> bool {
    matches!(bits, 1 | 8 | 16 | 32 | 64)
}

builders! {
    "pectin_nir_math_";
    imm_int(value: i32) -> Def;
    imm_int_n(value: u64, bits: u32) -> Def if int_width(bits);
    b2i(x: Pred<'a>, bits: u32) -> Def if int_width(bits);
    b2i32(x: Pred<'a>) -> Def;
    i2i(x: Def<'a>, bits: u32) -> Def if int_width(bits) && int_width(x.bits());
    u2u(x: Def<'a>, bits: u32) -> Def if int_width(bits) && int_width(x.bits());
    i2i32(x: Def<'a>) -> Def;
    u2u32(x: Def<'a>) -> Def;
    f2f16(x: Def<'a>) -> Def;
    f2f32(x: Def<'a>) -> Def;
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
    fadd_imm(x: Def<'a>, value: f64) -> Def if x.float_width();
    fsub_imm(value: f64, x: Def<'a>) -> Def if x.float_width();
    ilt_imm(x: Def<'a>, value: u64) -> Pred;
    ine_imm(x: Def<'a>, value: u64) -> Pred;
    ior_imm(x: Def<'a>, value: u64) -> Def;
    ishr_imm(x: Def<'a>, shift: u32) -> Def;
    bit_and(x: Def<'a>, y: Def<'a>) -> Def;
    bit_not(x: Def<'a>) -> Def;
    or(x: Pred<'a>, y: Pred<'a>) -> Pred;
    xor(x: Pred<'a>, y: Pred<'a>) -> Pred;
    equal_pred(x: Pred<'a>, y: Pred<'a>) -> Pred;
    select_pred(cond: Pred<'a>, x: Pred<'a>, y: Pred<'a>) -> Pred;
    pred_channel(x: Pred<'a>, index: u32) -> Pred if index < x.components();
    load(var: Local<'a>) -> Def;
}

// SAFETY: These declarations match air_math_abi.c and Mesa's nir_builder.h.
// Builder, Def, Pred and Local are transparent wrappers for shader-owned pointers.
unsafe extern "C" {
    fn pectin_nir_bits(x: *mut c_void) -> u32;
    fn pectin_nir_components(x: *mut c_void) -> u32;
    fn pectin_nir_math_vector<'a>(b: Builder<'a>, values: *const Def<'a>, n: u32) -> Def<'a>;
    fn pectin_nir_precise(b: Builder<'_>) -> u32;
    pub(super) fn pectin_nir_restore(b: Builder<'_>, flags: u32);
    fn pectin_nir_local<'a>(
        b: Builder<'a>,
        kind: LocalType,
        n: u32,
        name: *const c_char,
    ) -> Local<'a>;
    fn pectin_nir_store<'a>(b: Builder<'a>, var: Local<'a>, value: Def<'a>);
    fn pectin_nir_structured(b: Builder<'_>) -> bool;
    fn pectin_nir_append_block(b: Builder<'_>) -> *mut c_void;
    fn pectin_nir_goto(b: Builder<'_>, target: *mut c_void);
    fn pectin_nir_goto_if<'a>(
        b: Builder<'a>,
        target: *mut c_void,
        cond: Pred<'a>,
        other: *mut c_void,
    );
    fn pectin_nir_after_block(b: Builder<'_>, block: *mut c_void);
    fn pectin_nir_break_if<'a>(b: Builder<'a>, done: Pred<'a>);
    fn pectin_nir_atomic_ssa(b: Builder<'_>);
    fn nir_push_if<'a>(b: Builder<'a>, cond: Pred<'a>) -> *mut c_void;
    fn nir_pop_if(b: Builder<'_>, node: *mut c_void);
    fn nir_push_loop(b: Builder<'_>) -> *mut c_void;
    fn nir_pop_loop(b: Builder<'_>, node: *mut c_void);
}

impl Def<'_> {
    pub(crate) fn bits(self) -> u32 {
        // SAFETY: This definition remains live for the shader borrow.
        unsafe { pectin_nir_bits(self.0) }
    }

    pub(super) fn float_width(self) -> bool {
        matches!(self.bits(), 16 | 32 | 64)
    }

    pub(crate) fn components(self) -> u32 {
        // SAFETY: This definition remains live for the shader borrow.
        unsafe { pectin_nir_components(self.0) }
    }
}

impl Pred<'_> {
    pub(crate) fn components(self) -> u32 {
        // SAFETY: Predicates are live one-bit nir_def values.
        unsafe { pectin_nir_components(self.0) }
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
        let result = unsafe { pectin_nir_math_vector(self, values.as_ptr(), values.len() as u32) };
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

    pub(crate) fn precise<T>(self, emit: impl FnOnce() -> T) -> T {
        // SAFETY: Only this builder owns the FP controls. Nesting saves the
        // enclosing flags, preserving NaN comparisons and rounding errors.
        let saved = unsafe { pectin_nir_precise(self) };
        let result = emit();
        // SAFETY: The builder stays live across the synchronous emission.
        unsafe { pectin_nir_restore(self, saved) };
        result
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

#[repr(C)]
struct Loop {
    head: *mut c_void,
    exit: *mut c_void,
}

/// # Safety
/// Supply an exclusive builder and follow air_math.h's loop protocol.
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
#[cfg(feature = "comparison")]
mod comparison {
    use super::{
        Builder, Def, Loop, Pred, if_begin, if_end, int_width, loop_begin, loop_break_if, loop_end,
    };
    use crate::math;
    use core::ffi::{CStr, c_char, c_void};
    use core::ptr::null_mut;
    use core::slice;

    /// # Safety
    /// Supply an exclusive builder, a NUL-terminated name and the first min(count, 3)
    /// readable operands of that AIR intrinsic, live in this shader throughout.
    // SAFETY: Sole definition of air_math.h's mf_air_math.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_math<'a>(
        b: Builder<'a>,
        op: *const c_char,
        a: *const Def<'a>,
        count: u32,
        signed: bool,
    ) -> *mut c_void {
        if count == 0 {
            return null_mut();
        }
        // SAFETY: The name and operand array are borrowed only for this call.
        let op = unsafe { CStr::from_ptr(op) }.to_bytes();
        let used = math::operand_count(op, count as usize);
        // SAFETY: At most the first three caller-provided arguments are read.
        let args = unsafe { slice::from_raw_parts(a, used) };
        math::math(b, op, args, signed).map_or(null_mut(), |result| result.0)
    }

    /// # Safety
    /// Supply an exclusive builder, a NUL-terminated name and count readable
    /// shader operands for calls with one or two arguments.
    // SAFETY: Sole definition of air_math.h's mf_air_precise_math.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_precise_math<'a>(
        b: Builder<'a>,
        op: *const c_char,
        a: *const Def<'a>,
        count: u32,
    ) -> *mut c_void {
        if !(1..=2).contains(&count) {
            return null_mut();
        }
        // SAFETY: The caller provides a live string and at most two operands.
        let op = unsafe { CStr::from_ptr(op) }.to_bytes();
        // SAFETY: The operand array stays readable until the call returns.
        let args = unsafe { slice::from_raw_parts(a, count as usize) };
        math::precise_math(b, op, args).map_or(null_mut(), |result| result.0)
    }

    /// # Safety
    /// Supply an exclusive builder, same-width shader operands and writable space
    /// for one nir_def pointer. The shader retains both results.
    // SAFETY: Sole definition of air_math.h's mf_air_remainder.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_remainder<'a>(
        b: Builder<'a>,
        x: Def<'a>,
        y: Def<'a>,
        quotient: *mut Def<'a>,
    ) -> Def<'a> {
        let (r, q) = math::remainder(b, x, y);
        // SAFETY: The caller supplies aligned, writable output storage.
        unsafe { quotient.write(q) };
        r
    }

    /// # Safety
    /// Supply an exclusive builder and live integer operand in its shader.
    // SAFETY: Sole definition of air_math.h's mf_air_int_sat.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_int_sat<'a>(
        b: Builder<'a>,
        x: Def<'a>,
        from_signed: bool,
        to_signed: bool,
        bits: u32,
    ) -> Def<'a> {
        assert!(int_width(bits));
        math::int_sat(b, x, from_signed, to_signed, bits)
    }

    /// # Safety
    /// Supply an exclusive builder and live 32-bit float in its shader.
    // SAFETY: Sole definition of air_math.h's mf_air_float_to_int.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_float_to_int<'a>(
        b: Builder<'a>,
        x: Def<'a>,
        round: c_char,
        signed: bool,
        bits: u32,
    ) -> Def<'a> {
        assert!(int_width(bits));
        math::float_to_int(b, x, round.to_ne_bytes()[0], signed, bits)
    }

    /// # Safety
    /// Supply an exclusive builder and live 32-bit float in its shader.
    // SAFETY: Sole definition of air_math.h's mf_air_round_half.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_round_half<'a>(
        b: Builder<'a>,
        x: Def<'a>,
        round: c_char,
    ) -> Def<'a> {
        math::round_half(b, x, round.to_ne_bytes()[0])
    }

    /// # Safety
    /// Supply an exclusive builder and live floating operand in its shader.
    // SAFETY: Sole definition of air_math.h's mf_air_gamma_sign.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_air_gamma_sign<'a>(b: Builder<'a>, x: Def<'a>) -> Def<'a> {
        math::gamma_sign(b, x)
    }

    /// # Safety
    /// Supply an exclusive builder and a scalar predicate in the same shader.
    /// Pair with mf_if_end before leaving the enclosing control flow.
    // SAFETY: Sole definition of air_math.h's mf_if_begin.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_if_begin<'a>(b: Builder<'a>, cond: Pred<'a>) -> *mut c_void {
        // SAFETY: The fixture supplies the matching builder and control-flow state.
        unsafe { if_begin(b, cond) }
    }

    /// # Safety
    /// Supply the builder and join from the innermost open mf_if_begin.
    // SAFETY: Sole definition of air_math.h's mf_if_end.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_if_end(b: Builder<'_>, join: *mut c_void) {
        // SAFETY: The fixture supplies the matching builder and control-flow state.
        unsafe { if_end(b, join) }
    }

    /// # Safety
    /// Supply an exclusive builder and follow air_math.h's loop protocol.
    // SAFETY: Sole definition of air_math.h's mf_loop_begin.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_loop_begin(b: Builder<'_>) -> Loop {
        // SAFETY: The fixture supplies the matching builder and control-flow state.
        unsafe { loop_begin(b) }
    }

    /// # Safety
    /// Supply the exclusive state from mf_loop_begin exactly once, the same live
    /// builder and a scalar predicate from its shader.
    // SAFETY: Sole definition of air_math.h's mf_loop_break_if.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_loop_break_if<'a>(b: Builder<'a>, state: &mut Loop, done: Pred<'a>) {
        // SAFETY: The fixture supplies the matching builder and control-flow state.
        unsafe { loop_break_if(b, state, done) }
    }

    /// # Safety
    /// Supply the builder and state for the innermost open loop after its break.
    // SAFETY: Sole definition of air_math.h's mf_loop_end.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mf_loop_end(b: Builder<'_>, state: &Loop) {
        // SAFETY: The fixture supplies the matching builder and control-flow state.
        unsafe { loop_end(b, state) }
    }
}
