//! Scoped access to Mesa control flow and shader optimization passes.
use super::{PhantomData, c_void};

type Raw = *mut c_void;

// SAFETY: air_math_abi.c uses opaque Mesa pointers and fixed-width pass
// identifiers. Each optimization is synchronous and borrows its options.
unsafe extern "C" {
    #[cfg(any(native_unordered_test, native_unroll_test))]
    fn pectin_test_compute(name: *const core::ffi::c_char, width: u32, root: &mut Raw) -> Raw;
    fn pectin_air_entry(shader: Raw) -> Raw;
    fn pectin_air_next(node: Raw) -> Raw;
    fn pectin_air_children(node: Raw, first: &mut Raw, second: &mut Raw) -> u8;
    fn pectin_air_loop_control(node: Raw, allow: bool);
    fn pectin_air_optimize(shader: Raw, pass: Pass) -> bool;
    fn pectin_air_optimize_for_unroll(shader: Raw, pass: Pass, limit: u32) -> bool;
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
// The independent reference walks the same list for loops, indexing and
// control flags. Only optimization may invalidate a list and it requires &mut.
#[cfg_attr(native_unroll_test, derive(Clone, Copy))]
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

    pub(crate) fn optimize_for_unroll(&mut self, pass: Pass, limit: u32) -> bool {
        // SAFETY: No node handles survive this exclusive borrow. The
        // adapter restores the shader's original options before returning.
        unsafe { pectin_air_optimize_for_unroll(self.0, pass, limit) }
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

#[cfg(native_unroll_test)]
mod reference;
#[cfg(native_unordered_test)]
mod unordered;
#[cfg(native_unroll_test)]
mod workload;

/// # Safety
/// The caller supplies an exclusive shader with a finished CFG, a live
/// compiler configuration and no outstanding borrows of its definitions.
pub(crate) unsafe fn finish(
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
