//! Straight-line edits on the private compute clone. Each pass uses the
//! workgroup builder operations while the Mesa cursor owns the traversal.

#[cfg(native_variant_test)]
mod reference;

use super::{Builder, Def, Emit, Instr, Kind, Ops, Read, coarsen};
use crate::compiler::{BUFFERS, Placement, variant};
use crate::nir_ffi::{self, Kind as Pass, Open};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

#[repr(C)]
struct Access<'a> {
    value: Def<'a>,
    base: u32,
    alignment: u32,
    offset: u32,
    full: bool,
    store: bool,
}

#[repr(C)]
struct Instructions<'a> {
    wg: &'a Ops<'a>,
    before: unsafe extern "C" fn(Builder<'a>, Instr<'a>),
    local: unsafe extern "C" fn(Builder<'a>) -> Option<Def<'a>>,
    constants: unsafe extern "C" fn(Instr<'a>, &mut u64, &mut u64) -> bool,
    offsets: unsafe extern "C" fn(Builder<'a>, *const u32, u32) -> Option<Def<'a>>,
    unresolved: unsafe extern "C" fn(*mut c_void),
    shared: unsafe extern "C" fn(Instr<'a>, &mut MaybeUninit<Access<'a>>) -> bool,
    load: unsafe extern "C" fn(Builder<'a>, Instr<'a>, u32) -> Option<Def<'a>>,
    store: unsafe extern "C" fn(Builder<'a>, Instr<'a>, Def<'a>),
}

const _: () = {
    assert!(size_of::<Access>() == 24 && align_of::<Access>() == 8);
    assert!(offset_of!(Access, value) == 0 && offset_of!(Access, base) == 8);
    assert!(offset_of!(Access, alignment) == 12 && offset_of!(Access, offset) == 16);
    assert!(offset_of!(Access, full) == 20 && offset_of!(Access, store) == 21);
    assert!(size_of::<Instructions>() == 72 && align_of::<Instructions>() == 8);
    assert!(offset_of!(Instructions, wg) == 0 && offset_of!(Instructions, before) == 8);
    assert!(offset_of!(Instructions, local) == 16 && offset_of!(Instructions, constants) == 24);
    assert!(offset_of!(Instructions, offsets) == 32 && offset_of!(Instructions, unresolved) == 40);
    assert!(offset_of!(Instructions, shared) == 48 && offset_of!(Instructions, load) == 56);
    assert!(offset_of!(Instructions, store) == 64);
};

pub(crate) enum Edit<'a> {
    Partial([u32; 3]),
    Place(&'a Placement),
    Pack,
}

impl Edit<'_> {
    /// # Safety
    /// Supply cs_open_pass and its exclusive live variant job. The shader
    /// must have valid SSA sources and a fixed threadgroup layout for Place.
    /// Hold the job's error buffer and lock until the whole pass finishes.
    pub(crate) unsafe fn run(self, open: Open, job: *mut c_void) -> bool {
        let kind = match self {
            Self::Partial(_) => Pass::Partial,
            Self::Place(_) => Pass::Place,
            Self::Pack => Pass::Pack,
        };
        // SAFETY: These three kinds supply the immutable cs_instructions
        // table and a stationary non-null builder until the cursor finishes.
        let pass = unsafe { nir_ffi::begin(open, job, kind) };
        // SAFETY: The table is static, including the borrowed wg operations.
        let ops = unsafe { &*pass.context.cast::<Instructions<'_>>() };
        let builder = Builder(
            NonNull::new(pass.alu.nir).expect("Mesa builder"),
            PhantomData,
        );
        let b = Emit {
            ops: ops.wg,
            builder,
        };
        let mut unresolved = false;
        // SAFETY: Each visit borrows one live instruction. The saved next
        // instruction survives replacement or removal of the current one.
        // Every operand comes from this same shader and no handle escapes.
        unsafe {
            pass.run(|raw| {
                let instr = Instr(NonNull::new(raw).expect("Mesa instruction"), PhantomData);
                match self {
                    Self::Partial(whole) => {
                        let index = match Read(ops.wg).kind(instr) {
                            Kind::LocalIndex => true,
                            Kind::GlobalId => false,
                            _ => return false,
                        };
                        let old = (ops.wg.def)(instr).expect("invocation ID");
                        let bits = (ops.wg.shape)(old).bits;
                        (ops.before)(builder, instr);
                        let id = (ops.local)(builder).expect("local ID");
                        let value = variant::partial_id(&b, id, whole, index, bits);
                        (ops.wg.replace)(old, value);
                    }
                    Self::Place(layout) => {
                        if Read(ops.wg).kind(instr) != Kind::Ubo {
                            return false;
                        }
                        let old = (ops.wg.def)(instr).expect("UBO load");
                        let shape = (ops.wg.shape)(old);
                        let (mut slot, mut offset) = (0, 0);
                        if shape.bits != 32
                            || !(ops.constants)(instr, &mut slot, &mut offset)
                            || slot != BUFFERS as u64
                        {
                            return false;
                        }
                        let range = match variant::offset_slots(offset, shape.components) {
                            Ok(Some(range)) => range,
                            Ok(None) => return false,
                            Err(()) => {
                                unresolved = true;
                                return false;
                            }
                        };
                        let offsets = &layout.offsets[range];
                        (ops.before)(builder, instr);
                        let value = (ops.offsets)(builder, offsets.as_ptr(), shape.components)
                            .expect("threadgroup constants");
                        (ops.wg.replace)(old, value);
                    }
                    Self::Pack => {
                        let mut access = MaybeUninit::uninit();
                        if !(ops.shared)(instr, &mut access) {
                            return false;
                        }
                        let access = access.assume_init();
                        let shape = (ops.wg.shape)(access.value);
                        let words = variant::packed_words(
                            shape.components,
                            shape.bits,
                            access.full,
                            access.base,
                            access.alignment,
                            access.offset,
                        );
                        if words == 0 {
                            return false;
                        }
                        (ops.before)(builder, instr);
                        if access.store {
                            let packed = coarsen::pack_half(&b, access.value, words);
                            (ops.store)(builder, instr, packed);
                        } else {
                            let packed =
                                (ops.load)(builder, instr, words).expect("packed shared load");
                            let value = coarsen::unpack_half(&b, packed, words);
                            (ops.wg.replace)(access.value, value);
                        }
                    }
                }
                true
            });
        }
        if unresolved {
            // SAFETY: The job and its diagnostic buffer outlive the pass.
            unsafe { (ops.unresolved)(job) };
        }
        !unresolved
    }
}
