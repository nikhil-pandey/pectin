//! Mesa inline queries for argument-buffer resource slots.

use super::{Def, pointer::RawAddress};
use crate::air2nir::pointer::offset::{self, Resource};
use core::ffi::c_char;
use core::ptr::null;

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

/// # Safety
/// Supply a live shader address and exclusively lend the initialized,
/// disjoint record table, count and selected mask of mf_air_info. The
/// caller zeroes all records before translation. The slot is writable and
/// distinct from each input. Only success initializes the slot.
// SAFETY: Sole provider of mf_air_resource_slot in air2nir.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_resource_slot(
    address: RawAddress<'_>,
    sampler: bool,
    records: &mut [Resource; 32],
    count: &mut u32,
    mask: &mut u32,
    slot: *mut u32,
) -> *const c_char {
    match offset::resource_slot(address.decode(), sampler, records, count, mask) {
        Ok(value) => {
            // SAFETY: The native caller provides a distinct output word.
            unsafe { slot.write(value) };
            null()
        }
        Err(error) => error.as_ptr(),
    }
}
