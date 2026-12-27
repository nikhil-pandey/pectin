//! Scoped access to Mesa control flow and shader optimization passes.
use super::{PhantomData, c_void};

type Raw = *mut c_void;

// SAFETY: air_math_abi.c uses opaque Mesa pointers and fixed-width pass
// identifiers. The adapter invokes the callback once, synchronously.
unsafe extern "C" {
    fn pectin_air_entry(shader: Raw) -> Raw;
    fn pectin_air_next(node: Raw) -> Raw;
    fn pectin_air_children(node: Raw, first: &mut Raw, second: &mut Raw) -> u8;
    fn pectin_air_loop_control(node: Raw, allow: bool);
    fn pectin_air_unroll_passes(shader: Raw, limit: u32, run: unsafe extern "C" fn(Raw));
    fn pectin_air_optimize(shader: Raw, pass: Pass) -> bool;
    fn pectin_air_zero_undef64(shader: Raw);
    fn pectin_air_has_64bit_defs(shader: Raw) -> bool;
}

#[repr(u8)]
pub(crate) enum Pass {
    Ssa,
    Scalar,
    Copy,
    Fold,
    Algebraic,
    Cse,
    Dce,
    Unroll,
    ScalarPhis,
    SplitPhis64,
    LowerInt64,
    IndirectDerefs,
    Subgroups,
    Gradients,
}

pub(crate) struct Shader(Raw);
pub(crate) struct List<'a>(Raw, PhantomData<&'a Shader>);
pub(crate) struct Loop<'a>(Raw, PhantomData<&'a Shader>);

pub(crate) enum Node<'a> {
    Block,
    IndexedArray,
    Branch(List<'a>, List<'a>),
    Loop(Loop<'a>, List<'a>),
}

impl Shader {
    pub(crate) fn body(&self) -> List<'_> {
        // SAFETY: The caller supplied an entry point. The borrow prevents
        // optimization passes from invalidating nodes during traversal.
        List(unsafe { pectin_air_entry(self.0) }, PhantomData)
    }

    pub(crate) fn optimize(&mut self, pass: Pass) -> bool {
        // SAFETY: No node handles survive this exclusive borrow.
        unsafe { pectin_air_optimize(self.0, pass) }
    }

    pub(crate) fn zero_undef64(&mut self) {
        // SAFETY: The exclusive borrow prevents other uses of definitions
        // while Mesa replaces them with constants of the same shape.
        unsafe { pectin_air_zero_undef64(self.0) }
    }

    pub(crate) fn has_64bit_defs(&self) -> bool {
        // SAFETY: Mesa only inspects definitions in this live shader.
        unsafe { pectin_air_has_64bit_defs(self.0) }
    }
}

impl<'a> Iterator for List<'a> {
    type Item = Node<'a>;

    fn next(&mut self) -> Option<Node<'a>> {
        let current = self.0;
        if current.is_null() {
            return None;
        }
        let mut first = core::ptr::null_mut();
        let mut second = core::ptr::null_mut();
        // SAFETY: Only entry, children and next create list handles. Mesa
        // lends their nodes until the next mutating shader pass.
        let kind = unsafe {
            self.0 = pectin_air_next(current);
            pectin_air_children(current, &mut first, &mut second)
        };
        Some(match kind {
            0 => Node::Block,
            1 => Node::Branch(List(first, PhantomData), List(second, PhantomData)),
            2 => Node::Loop(Loop(current, PhantomData), List(first, PhantomData)),
            3 => Node::IndexedArray,
            _ => unreachable!(),
        })
    }
}

impl Loop<'_> {
    pub(crate) fn allow_unroll(self, allow: bool) {
        // SAFETY: Constructed only for a loop. Writing the scalar hint
        // preserves the lists and cannot invalidate another handle.
        unsafe { pectin_air_loop_control(self.0, allow) }
    }
}

/// # Safety
/// Called synchronously by pectin_air_unroll_passes with an exclusive
/// shader and temporary options valid until the callback returns.
unsafe extern "C" fn run(shader: Raw) {
    crate::air2nir::unroll::run(&mut Shader(shader));
}

/// # Safety
/// Lend a valid, exclusive NIR shader with entry point and compiler
/// options for the duration of the optimization sequence.
// SAFETY: Sole implementation of mf_air_unroll in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_unroll(shader: Raw) {
    Shader(shader).unroll();
}

impl Shader {
    pub(crate) fn unroll(&mut self) {
        if crate::air2nir::unroll::needed(self) {
            // SAFETY: The initial scan is complete. The adapter restores the
            // shader's original options before its stack frame goes away.
            unsafe { pectin_air_unroll_passes(self.0, 64, run) }
        }
    }
}

/// # Safety
/// Lend a valid, exclusive NIR shader with an entry point and compiler
/// options. Discard any handles to definitions that lowering may replace.
// SAFETY: Sole implementation of mf_air_lower_int64 in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_lower_int64(shader: Raw) -> bool {
    crate::air2nir::lower_int64(&mut Shader(shader))
}

/// # Safety
/// The caller supplies an exclusive shader with a finished CFG, a live
/// compiler configuration and no outstanding borrows of its definitions.
// SAFETY: Sole implementation of mf_air_finish in air2nir.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_finish(
    shader: Raw,
    compute: bool,
    private_arrays: bool,
    subgroups: bool,
    int64: bool,
    gradients: bool,
) -> bool {
    crate::air2nir::finish(
        &mut Shader(shader),
        compute,
        private_arrays,
        subgroups,
        int64,
        gradients,
    )
}
