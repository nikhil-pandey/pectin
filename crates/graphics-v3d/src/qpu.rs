//! Mesa 26.3.2 src/broadcom/qpu/qpu_instr.h, Copyright © 2016 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
//! Decode only the selected arm of the Mesa result. The upstream unpacker
//! in src/broadcom/qpu/qpu_pack.c leaves unused fields uninitialized.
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

#[repr(C)]
struct Native {
    kind: u32,
    signals: [MaybeUninit<u8>; 3],
    _addresses_and_flags: [MaybeUninit<u8>; 29],
    instruction: Operation,
}

#[repr(C)]
union Operation {
    alu: [Pipe; 2],
    branch: Branch,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Pipe {
    opcode: u32,
    _inputs: [MaybeUninit<u32>; 4],
    address: u8,
    magic: bool,
    _packing: [MaybeUninit<u8>; 6],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Branch {
    _condition_and_destinations: [MaybeUninit<u32>; 4],
    uniform: bool,
    _target: [MaybeUninit<u8>; 7],
}

#[derive(Default)]
pub(crate) struct Instruction {
    pub add: u32,
    pub mul: u32,
    pub thrsw: bool,
    pub ldtlb: bool,
    pub ldtlbu: bool,
    #[cfg(any(
        native_command_list,
        feature = "diagnostic",
        all(feature = "compiler-test", feature = "hosted")
    ))]
    pub uniforms: Uniforms,
}

#[cfg(any(
    native_command_list,
    feature = "diagnostic",
    all(feature = "compiler-test", feature = "hosted")
))]
#[derive(Default)]
pub(crate) struct Uniforms {
    pub load: bool,
    pub wrtmuc: bool,
    pub writes: [(bool, u8); 2],
}

const _: () = {
    assert!(size_of::<Native>() == 92 && align_of::<Native>() == 4);
    assert!(offset_of!(Native, kind) == 0 && offset_of!(Native, signals) == 4);
    assert!(offset_of!(Native, instruction) == 36 && size_of::<Operation>() == 56);
    assert!(size_of::<Pipe>() == 28 && offset_of!(Pipe, opcode) == 0);
    assert!(offset_of!(Pipe, address) == 20 && offset_of!(Pipe, magic) == 21);
    assert!(size_of::<Branch>() == 24 && offset_of!(Branch, uniform) == 16);
};

// SAFETY: qpu_instr.h and mfv3d_shader_abi.c check the LP64 layout and
// opcode numbers. The decoder retains neither input nor output storage.
unsafe extern "C" {
    fn v3d_qpu_instr_unpack(info: &DeviceInfo, word: u64, out: *mut Native) -> bool;
}

pub(crate) fn unpack(info: &DeviceInfo, word: u64) -> Option<Instruction> {
    let mut raw = MaybeUninit::<Native>::uninit();
    // SAFETY: The device supplies initialized Mesa info. Success initializes
    // the tag, then either a branch with its uniform bit or both ALU pipes
    // with their opcode, address, magic-write bit and the common signal map.
    // The union and MaybeUninit fields keep all other bytes opaque.
    unsafe {
        if !v3d_qpu_instr_unpack(info, word, raw.as_mut_ptr()) {
            return None;
        }
        let decoded = raw.assume_init_ref();
        if decoded.kind != 0 {
            return Some(Instruction {
                add: u32::MAX,
                mul: u32::MAX,
                #[cfg(any(
                    native_command_list,
                    feature = "diagnostic",
                    all(feature = "compiler-test", feature = "hosted")
                ))]
                uniforms: Uniforms {
                    load: decoded.instruction.branch.uniform,
                    ..Uniforms::default()
                },
                ..Instruction::default()
            });
        }
        let [add, mul] = decoded.instruction.alu;
        // Mesa's signal table packs thread switching and uniforms in
        // byte zero, then tile-buffer loads and TMU control in byte one.
        let first = decoded.signals[0].assume_init();
        let second = decoded.signals[1].assume_init();
        Some(Instruction {
            add: add.opcode,
            mul: mul.opcode,
            thrsw: first & 1 != 0,
            ldtlb: second & 1 != 0,
            ldtlbu: second & 2 != 0,
            #[cfg(any(
                native_command_list,
                feature = "diagnostic",
                all(feature = "compiler-test", feature = "hosted")
            ))]
            uniforms: Uniforms {
                load: first & 2 != 0 || first & 8 != 0, // ldunif or ldunifrf
                wrtmuc: second & 16 != 0,
                writes: [(add.magic, add.address), (mul.magic, mul.address)],
            },
        })
    }
}
