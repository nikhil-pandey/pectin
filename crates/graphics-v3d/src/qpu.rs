//! Mesa 26.3.2 src/broadcom/qpu/qpu_instr.h, Copyright © 2016 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
//! Mesa unpacks an opaque instruction. Its native adapter projects only the
//! active union arm, leaving command validation and signal counting in Rust.
#![allow(
    unsafe_code,
    reason = "Mesa QPU unpacker and the active native bitfields"
)]

use crate::abi::DeviceInfo;
use core::mem::{MaybeUninit, offset_of};

pub(crate) const BALLOT: u32 = 96;
pub(crate) const SETNNMODE_UU: u32 = 103;
pub(crate) const SETNNMODE_SU: u32 = 104;
pub(crate) const SETNNMODE_US: u32 = 105;
pub(crate) const SETNNMODE_SS: u32 = 106;
pub(crate) const UMUL24_RTOP0: u32 = 3;
pub(crate) const V8DOT: u32 = 21;

#[repr(C, align(4))]
struct Native([MaybeUninit<u8>; 92]);

#[repr(C)]
#[derive(Default)]
pub(crate) struct Instruction {
    pub add: u32,
    pub mul: u32,
    pub thrsw: bool,
    pub ldtlb: bool,
    pub ldtlbu: bool,
    pub ldunif: bool,
    pub ldunifrf: bool,
    pub wrtmuc: bool,
    pub add_magic: bool,
    pub add_address: u8,
    pub mul_magic: bool,
    pub mul_address: u8,
    pub branch_uniform: bool,
}

const _: () = {
    assert!(size_of::<Native>() == 92 && align_of::<Native>() == 4);
    assert!(size_of::<Instruction>() == 20 && align_of::<Instruction>() == 4);
    assert!(offset_of!(Instruction, thrsw) == 8);
    assert!(offset_of!(Instruction, add_magic) == 14);
    assert!(offset_of!(Instruction, branch_uniform) == 18);
};

// SAFETY: qpu_instr.h and mfv3d_shader_abi.c check the storage, projected
// fields and opcode numbers. Neither call retains its arguments.
unsafe extern "C" {
    fn v3d_qpu_instr_unpack(info: &DeviceInfo, word: u64, out: *mut Native) -> bool;
    fn pectin_qpu_fields(instruction: *const Native, fields: &mut Instruction);
}

pub(crate) fn unpack(info: &DeviceInfo, word: u64) -> Option<Instruction> {
    let mut raw = MaybeUninit::<Native>::uninit();
    let mut fields = Instruction::default();
    // SAFETY: The device supplies its initialized Mesa info. Only a successful
    // decode initializes the tag and active arm. Branches have no ALU signals.
    unsafe {
        if !v3d_qpu_instr_unpack(info, word, raw.as_mut_ptr()) {
            return None;
        }
        pectin_qpu_fields(raw.as_ptr(), &mut fields);
    }
    Some(fields)
}
