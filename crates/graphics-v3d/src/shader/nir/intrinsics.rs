//! Fragment output and compute group rewrites from mfv3d_shader_abi.c at 66b4c7c8.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{Builder, Definition, Nir, NirPass, Operand, Raw, pectin_shader_ops};
use core::mem::{MaybeUninit, offset_of};
use core::ptr::null_mut;

const SAMPLE_MASK: u32 = 3;
const DATA0: u32 = 4;
const MAX_SAMPLES: i32 = 4;

#[derive(Clone, Copy)]
pub(super) enum Pass {
    Samples(bool),
    SampleMask,
    Alpha,
    Clamp(u8),
    GroupBase,
}

// Read only the opcode and, for loads, the definition. Mesa's generated
// accessors decode the store indices. Its sources follow this header.
#[repr(C)]
struct Intrinsic {
    _instruction: [MaybeUninit<u64>; 4],
    definition: MaybeUninit<Definition>,
    opcode: u32,
    _indices: [MaybeUninit<u8>; 52],
}

// Mesa stores the seven-bit output location at the start of this record.
// All remaining flags are opaque, including any unused padding.
#[repr(C)]
struct Semantics {
    fields: u32,
    _flags: MaybeUninit<u32>,
}

struct Store {
    source: Raw,
    value: *mut Definition,
    location: u32,
    first: u32,
    mask: u32,
}

const _: () = {
    assert!(size_of::<Intrinsic>() == 112 && align_of::<Intrinsic>() == 8);
    assert!(offset_of!(Intrinsic, definition) == 32 && offset_of!(Intrinsic, opcode) == 56);
    assert!(size_of::<Semantics>() == 8 && align_of::<Semantics>() == 4);
};

// SAFETY: mfv3d_shader_abi.c provides the Mesa inline addresses and
// checks the intrinsic header, source array offset and IO semantics.
unsafe extern "C" {
    safe static pectin_pass_nir_intrinsic_io_semantics: unsafe extern "C" fn(Raw) -> Semantics;
    safe static pectin_pass_nir_intrinsic_component: unsafe extern "C" fn(Raw) -> u32;
    safe static pectin_pass_nir_intrinsic_write_mask: unsafe extern "C" fn(Raw) -> u32;
}

impl Store {
    /// # Safety
    /// Supply a live store_output instruction. Keep its first source
    /// and value intact until the replacement is ready.
    unsafe fn read(instruction: *mut Intrinsic) -> Self {
        // SAFETY: The opcode selects the generated indices and guarantees
        // at least one initialized source in the trailing array.
        unsafe {
            debug_assert_eq!((*instruction).opcode, pectin_shader_ops.store_output);
            let source = instruction.add(1).cast::<Operand>();
            Self {
                source: source.cast(),
                value: (*source).def,
                location: pectin_pass_nir_intrinsic_io_semantics(instruction.cast()).fields & 0x7f,
                first: pectin_pass_nir_intrinsic_component(instruction.cast()),
                mask: pectin_pass_nir_intrinsic_write_mask(instruction.cast()),
            }
        }
    }
}

impl Nir {
    pub(super) fn lower(&mut self, pass: Pass) {
        // SAFETY: The exclusive shader remains live throughout the pass.
        // Only intrinsics reach this visitor. No handle escapes.
        unsafe {
            NirPass::Intrinsics.run(self.raw(), |builder, instruction| {
                pass.lower(builder, instruction)
            });
        }
    }
}

impl Pass {
    /// # Safety
    /// The builder and intrinsic must belong to the current traversal.
    unsafe fn lower(self, builder: &mut Builder, instruction: Raw) -> bool {
        let ops = &pectin_shader_ops;
        let intrinsic = instruction.cast::<Intrinsic>();
        // SAFETY: All intrinsics have an opcode. Only the two selected
        // loads have their definitions accessed through this pointer.
        let opcode = unsafe { (*intrinsic).opcode };
        // SAFETY: Forming the address leaves a store's unused bytes unread.
        let def = unsafe { (&raw mut (*intrinsic).definition).cast::<Definition>() };
        // SAFETY: Each branch uses only the fields valid for that opcode.
        // The pass saved the next instruction before a replace can unlink
        // the current one. New definitions all belong to this function.
        unsafe {
            match self {
                Self::Samples(msaa) if opcode == ops.raster_samples => {
                    builder.before(instruction);
                    let count = (ops.integer)(builder, if msaa { MAX_SAMPLES } else { 1 });
                    (ops.replace)(def.cast(), count);
                }
                Self::GroupBase if opcode == ops.workgroup_id => {
                    // Hardware group IDs restart at zero in each 16-bit slice.
                    // Add the uniform slice origin to obtain Metal's 32-bit ID.
                    builder.after(instruction);
                    let base = (ops.group_base)(builder, u32::from((*def).bits));
                    let sum = (ops.add)(builder, def.cast(), base);
                    (ops.rewrite_after)(def.cast(), sum);
                }
                Self::SampleMask | Self::Alpha | Self::Clamp(_) if opcode == ops.store_output => {
                    let store = Store::read(intrinsic);
                    return self.store(builder, instruction, store);
                }
                _ => return false,
            }
        }
        true
    }

    /// # Safety
    /// Supply the current store_output and its live first source. A fragment
    /// output store addresses at most four channels of one target.
    unsafe fn store(self, builder: &mut Builder, instruction: Raw, store: Store) -> bool {
        let ops = &pectin_shader_ops;
        let value = store.value.cast();
        // SAFETY: The store's value is an initialized SSA definition.
        let count = u32::from(unsafe { (*store.value).components });
        let first = store.first;
        match self {
            Self::SampleMask if store.location == SAMPLE_MASK => {
                // For single sampling Metal tests bit zero, while SETMSF
                // applies every bit to the coverage mask. Replicate bit zero.
                // SAFETY: The mask is scalar. Keep the original builder order.
                unsafe {
                    builder.before(instruction);
                    let low = (ops.and_imm)(builder, value, 1);
                    let keep = (ops.to_bool)(builder, low);
                    let all = (ops.integer)(builder, -1);
                    let none = (ops.integer)(builder, 0);
                    let mask = (ops.select)(builder, keep, all, none);
                    (ops.rewrite)(store.source, mask);
                }
                return true;
            }
            // Apple forces alpha on output zero only. Other targets retain
            // their computed alpha, even with multisampling enabled.
            Self::Alpha
                if store.location == DATA0
                    && first <= 3
                    && first + count > 3
                    && store.mask & (1 << (3 - first)) != 0 => {}
            Self::Clamp(targets)
                if (DATA0..DATA0 + 8).contains(&store.location)
                    && targets & (1 << (store.location - DATA0)) != 0 => {}
            _ => return false,
        }

        let mut channels = [null_mut(); 4];
        // SAFETY: This output has at most four channels. Mesa consumes the
        // initialized prefix synchronously before we replace the store source.
        unsafe {
            builder.before(instruction);
            for (index, channel) in channels[..count as usize].iter_mut().enumerate() {
                let component = first + index as u32;
                *channel = match self {
                    Self::Alpha if component == 3 => {
                        (ops.float_imm)(builder, 1.0, u32::from((*store.value).bits))
                    }
                    // RGB10A2_UINT uses a 16-bit tile buffer. Clamp before
                    // the final write would discard the high bits.
                    Self::Clamp(_) => {
                        let scalar = (ops.channel)(builder, value, index as u32);
                        (ops.umin_imm)(builder, scalar, if component < 3 { 1023 } else { 3 })
                    }
                    _ => (ops.channel)(builder, value, index as u32),
                };
            }
            let result = (ops.vector)(builder, channels.as_mut_ptr(), count);
            (ops.rewrite)(store.source, result);
        }
        true
    }
}
