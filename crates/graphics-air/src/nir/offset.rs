//! Mesa inline queries for argument-buffer resource slots.

use super::Def;
#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Scalar<'a> {
    def: Def<'a>,
    component: u32,
}

const _: () = {
    assert!(size_of::<Scalar>() == 16 && align_of::<Scalar>() == 8);
    assert!(core::mem::offset_of!(Scalar, component) == 8);
};

pub(crate) enum Term<'a> {
    Constant(u32),
    Add(Scalar<'a>, Scalar<'a>),
}

// SAFETY: air_math_abi.c checks nir_scalar's layout. It borrows the shader
// and writes a constant or two source scalars without retaining any slots.
unsafe extern "C" {
    fn pectin_nir_offset_term<'a>(
        scalar: Scalar<'a>,
        value: &mut u32,
        left: &mut Scalar<'a>,
        right: &mut Scalar<'a>,
    ) -> u32;
}

impl<'a> Scalar<'a> {
    pub(crate) fn first(def: Def<'a>) -> Self {
        Self { def, component: 0 }
    }

    pub(crate) fn term(self) -> Option<Term<'a>> {
        let (mut left, mut right) = (self, self);
        let mut value = 0;
        // SAFETY: The initial component is zero in a live definition.
        // Subsequent components are Mesa's resolved swizzles in this shader.
        match unsafe { pectin_nir_offset_term(self, &mut value, &mut left, &mut right) } {
            1 => Some(Term::Constant(value)),
            2 => Some(Term::Add(left, right)),
            _ => None,
        }
    }
}
