//! Straight-line edits on the private compute clone. Each pass uses the
//! workgroup builder operations while the Mesa cursor owns the traversal.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_intrinsics_indices_h.py}.
//! Copyright © 2014 Connor Abbott, © 2018 Red Hat, © 2020 Valve Corporation.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.

#[cfg(native_variant_test)]
mod reference;

use super::{Builder, Def, Emit, Instr, Kind, Read, analysis, coarsen, passes::Context};
use crate::compiler::{BUFFERS, Placement, variant};
use crate::nir_ffi::{self, Kind as Pass, Open};
use crate::sampling_nir::{Alu, instruction, lower::Inputs};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::ptr::NonNull;

// SAFETY: compiler_abi.c exposes the pinned Mesa inline index readers.
// Only shared-memory loads and stores have these indices.
unsafe extern "C" {
    safe static pectin_sample_inline_intrinsic_base: unsafe extern "C" fn(*mut c_void) -> i32;
    safe static pectin_sample_inline_intrinsic_align_mul: unsafe extern "C" fn(*mut c_void) -> u32;
    safe static pectin_sample_inline_intrinsic_align_offset:
        unsafe extern "C" fn(*mut c_void) -> u32;
    safe static pectin_sample_inline_intrinsic_write_mask: unsafe extern "C" fn(*mut c_void) -> u32;
}

struct Access<'a> {
    value: Def<'a>,
    address: Def<'a>,
    base: u32,
    alignment: u32,
    offset: u32,
    full: bool,
    store: bool,
}

impl<'a> Access<'a> {
    /// # Safety
    /// Supply a linked instruction, retaining its operands and destination
    /// until the last use of the returned access.
    unsafe fn read(instr: Instr<'a>) -> Option<Self> {
        let raw = instr.0.as_ptr();
        // SAFETY: The instruction tag precedes the intrinsic projection.
        // A store has a value and address. A load has only its address.
        unsafe {
            if instruction::tag(raw) != instruction::INTRINSIC {
                return None;
            }
            let inputs = Inputs::new(raw);
            let store = inputs.shared_store()?;
            let value = if store {
                inputs.value(0)
            } else {
                instr.definition().expect("shared load")
            };
            Some(Self {
                value,
                address: inputs.value(u32::from(store)),
                base: pectin_sample_inline_intrinsic_base(raw) as u32,
                alignment: pectin_sample_inline_intrinsic_align_mul(raw),
                offset: pectin_sample_inline_intrinsic_align_offset(raw),
                full: !store || pectin_sample_inline_intrinsic_write_mask(raw) == mask(value),
                store,
            })
        }
    }

    fn load(&self, alu: Alu<'a>, words: u32) -> Def<'a> {
        alu.load_shared(
            words,
            32,
            self.address,
            self.base as i32,
            self.alignment,
            self.offset,
        )
    }

    fn write(&self, alu: Alu<'a>, packed: Def<'a>) {
        alu.store_shared(
            packed,
            self.address,
            self.base as i32,
            self.alignment,
            self.offset,
            mask(packed),
        );
    }
}

fn mask(value: Def<'_>) -> u32 {
    let (components, _) = value.shape();
    (1u32 << components) - 1
}

fn offsets<'a>(alu: Alu<'a>, values: &[u32]) -> Def<'a> {
    let mut lanes = [None; 16];
    let lanes = &mut lanes[..values.len()];
    for (lane, &value) in lanes.iter_mut().zip(values) {
        *lane = Some(alu.imm_int(value as i32));
    }
    alu.vector(lanes)
}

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
        // SAFETY: Each pass lends the stationary builder until the cursor finishes.
        let pass = unsafe { nir_ffi::begin(open, job, kind) };
        let ops = analysis::workgroup().0;
        let alu = pass.alu;
        let builder = Builder(
            NonNull::new(pass.alu.nir).expect("Mesa builder"),
            PhantomData,
        );
        let b = Emit { ops, builder };
        let mut unresolved = false;
        // SAFETY: Each visit borrows one live instruction. The saved next
        // instruction survives replacement or removal of the current one.
        // Every operand comes from this same shader and no handle escapes.
        unsafe {
            pass.run(|raw| {
                let instr = Instr(NonNull::new(raw).expect("Mesa instruction"), PhantomData);
                match self {
                    Self::Partial(whole) => {
                        let index = match Read(ops).kind(instr) {
                            Kind::LocalIndex => true,
                            Kind::GlobalId => false,
                            _ => return false,
                        };
                        let old = instr.definition().expect("invocation ID");
                        let bits = old.checked_shape().bits;
                        alu.before(raw);
                        let id = alu.load_local_invocation_id();
                        let value = variant::partial_id(&b, id, whole, index, bits);
                        old.replace_intrinsic(value);
                    }
                    Self::Place(layout) => {
                        if Read(ops).kind(instr) != Kind::Ubo {
                            return false;
                        }
                        let old = instr.definition().expect("UBO load");
                        let shape = old.checked_shape();
                        if shape.bits != 32 {
                            return false;
                        }
                        let Some(load) = Inputs::new(raw).constant_load() else {
                            return false;
                        };
                        if load.buffer != BUFFERS as u64 {
                            return false;
                        }
                        let range = match variant::offset_slots(load.offset, shape.components) {
                            Ok(Some(range)) => range,
                            Ok(None) => return false,
                            Err(()) => {
                                unresolved = true;
                                return false;
                            }
                        };
                        alu.before(raw);
                        let value = offsets(alu, &layout.offsets[range]);
                        old.replace_intrinsic(value);
                    }
                    Self::Pack => {
                        let Some(access) = Access::read(instr) else {
                            return false;
                        };
                        let shape = access.value.checked_shape();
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
                        alu.before(raw);
                        if access.store {
                            let packed = coarsen::pack_half(&b, access.value, words);
                            access.write(alu, packed);
                            instruction::remove(raw, None);
                        } else {
                            let packed = access.load(alu, words);
                            let value = coarsen::unpack_half(&b, packed, words);
                            access.value.replace_intrinsic(value);
                        }
                    }
                }
                true
            });
        }
        if unresolved {
            // SAFETY: The job and its diagnostic buffer outlive the pass.
            unsafe { (*job.cast::<Context<'_>>()).report_offset() };
        }
        !unresolved
    }
}
