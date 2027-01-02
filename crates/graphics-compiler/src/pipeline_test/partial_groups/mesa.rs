//! The interpreter borrows one private Mesa 26.3.2 NIR tree per captured
//! pipeline. Capture moved from native/compiler_abi.c at b4e4770e.
//! See src/compiler/nir/{nir.h,nir_constant_expressions.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::super::nir;
use super::Dimensions;
use crate::coarsen_ffi::{
    Control, JumpInstruction, incoming_value, nir_instr_def, pectin_sample_inline_cf_node_next,
    pectin_sample_inline_if_first_else_block, pectin_sample_inline_if_first_then_block,
    pectin_sample_inline_intrinsic_base, pectin_sample_inline_intrinsic_execution_scope,
    pectin_sample_inline_loop_first_block,
};
use crate::nir_ffi::{
    ShaderPrefix, first_instruction, next_instruction, nir_shader_clone,
    pectin_sample_inline_shader_get_entrypoint, start_block,
};
use crate::sampling_nir::{Def, instruction, lower::Inputs};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use pectin_graphics_v3d::compiler::{NirAlu, NirOptimization};

type Ptr = *mut c_void;

// Each Mesa constant is a union. Copy all eight bytes, including unused
// high bytes, and only read the field selected by the current operation.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) union Number {
    storage: u64,
    word: u32,
    condition: bool,
}

pub(super) type Value = [Number; 16];
pub(super) const ZERO: Value = [Number { storage: 0 }; 16];

impl Number {
    pub(super) fn word(self) -> u32 {
        // SAFETY: This interpreter reads only 32-bit indices, offsets,
        // shared words and SSBO contents through this field.
        unsafe { self.word }
    }

    pub(super) fn test(self) -> bool {
        // SAFETY: Only the 1-bit SSA condition of a nir_if is tested.
        unsafe { self.condition }
    }

    pub(super) fn set(&mut self, value: u32) {
        self.word = value;
    }
}

#[repr(C, align(8))]
struct Implementation {
    _blocks_and_locals: [MaybeUninit<u64>; 15],
    ssa_alloc: u32,
}

#[repr(C)]
struct Constant {
    _instruction_and_def: [MaybeUninit<u64>; 7],
    values: [Number; 0],
}

const _: () = {
    assert!(size_of::<Number>() == 8 && align_of::<Number>() == 8);
    assert!(offset_of!(Implementation, ssa_alloc) == 120);
    assert!(offset_of!(Constant, values) == 56);
};

// SAFETY: compiler_abi.c verifies the record offsets, tags and packed enums.
// Mesa numbers a private implementation and evaluates the supplied constant
// vectors synchronously without retaining their addresses.
unsafe extern "C" {
    fn nir_index_ssa_defs(implementation: Ptr);
    safe static pectin_sample_inline_intrinsic_has_base: unsafe extern "C" fn(Ptr) -> bool;
    safe static pectin_sample_inline_intrinsic_atomic_op: unsafe extern "C" fn(Ptr) -> u32;
    fn nir_eval_const_opcode(
        op: u32,
        dest: *mut Number,
        poison: *mut u16,
        components: u32,
        bits: u32,
        src: *mut *mut Number,
        mode: u32,
    );
}

pub(super) struct Shader {
    root: Ptr,
    pub size: Dimensions,
    pub defs: usize,
    pub body: Vec<Node>,
    pub limits: u32,
}

impl Shader {
    /// # Safety
    /// Borrow a valid lowered compute shader before V3D takes ownership.
    pub(super) unsafe fn capture(shader: Ptr) -> Self {
        // SAFETY: Every transformation runs on the private clone. Index SSA
        // after lowering and folding, before counting grid reads. The graph
        // remains unchanged until Drop releases the clone.
        unsafe {
            let root = nir_shader_clone(ptr::null_mut(), shader);
            assert!(!root.is_null());
            NirOptimization::LowerVariables.run(root);
            NirOptimization::ConstantFolding.run(root);
            let entry = pectin_sample_inline_shader_get_entrypoint(root);
            nir_index_ssa_defs(entry);
            let limits = nir::grid_reads(root);
            Self {
                root,
                size: (*root.cast::<ShaderPrefix>()).workgroup.map(u32::from),
                defs: (*entry.cast::<Implementation>()).ssa_alloc as usize,
                body: nodes(start_block(entry)),
                limits,
            }
        }
    }
}

impl Drop for Shader {
    fn drop(&mut self) {
        // SAFETY: Only this owner frees the private clone after all slices.
        unsafe { nir::ralloc_free(self.root) };
    }
}

pub(super) enum Node {
    Block(Ptr, Vec<Phi>, Vec<Instruction>),
    If(usize, Vec<Node>, Vec<Node>),
    Loop(Vec<Node>),
}

pub(super) struct Phi {
    phi: Ptr,
    pub dst: usize,
}

impl Phi {
    pub(super) fn source(&self, from: Ptr) -> usize {
        // SAFETY: Each active lane arrived along an edge of this phi's block.
        unsafe { incoming_value(self.phi, from).index() }
    }
}

pub(super) enum Instruction {
    Constant(usize, Box<[Number]>),
    Alu(Alu),
    Jump(Jump),
    Barrier(bool),
    Intrinsic(Intrinsic),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Jump {
    None,
    Break,
    Continue,
    Other,
}

pub(super) struct Intrinsic {
    pub name: &'static [u8],
    pub dst: usize,
    pub count: usize,
    pub src: [usize; 3],
    pub base: u32,
    pub iadd: bool,
}

struct Input {
    source: usize,
    swizzle: [u8; 16],
    count: usize,
}

pub(super) struct Alu {
    opcode: u32,
    dst: usize,
    components: u32,
    bits: u32,
    inputs: Vec<Input>,
}

impl Alu {
    /// # Safety
    /// Supply a retained ALU instruction and its complete operand metadata.
    unsafe fn read(raw: Ptr, dst: usize, components: usize) -> Self {
        // SAFETY: Each selected source is live in the same indexed graph.
        unsafe {
            let alu = NirAlu::read(raw).expect("ALU instruction");
            let (opcode, bits) = alu.evaluation();
            let mut inputs = Vec::new();
            for i in 0..u32::from(alu.input_count()) {
                let (raw, swizzle, count) = alu.evaluation_input(i);
                let source = Def::from_raw(raw).expect("ALU source").index();
                inputs.push(Input {
                    source,
                    swizzle,
                    count,
                });
            }
            Self {
                opcode,
                dst,
                components: components as u32,
                bits,
                inputs,
            }
        }
    }

    pub(super) fn evaluate(&self, defs: &mut [Value]) {
        let mut from = [ZERO; 16];
        let mut src = [ptr::null_mut(); 16];
        for (i, input) in self.inputs.iter().enumerate() {
            for (c, channel) in input.swizzle[..input.count].iter().enumerate() {
                from[i][c] = defs[input.source][usize::from(*channel)];
            }
            src[i] = from[i].as_mut_ptr();
        }
        // SAFETY: Source swizzles, destination width and opcode are from
        // one live ALU instruction. Each row has room for a full NIR vector.
        unsafe {
            nir_eval_const_opcode(
                self.opcode,
                defs[self.dst].as_mut_ptr(),
                ptr::null_mut(),
                self.components,
                self.bits,
                src.as_mut_ptr(),
                0,
            );
        }
    }
}

/// # Safety
/// The clone owns the complete structured list beginning at node.
unsafe fn nodes(mut node: Ptr) -> Vec<Node> {
    let mut list = Vec::new();
    while !node.is_null() {
        let current = node.cast::<Control>();
        // SAFETY: Every linked node has a checked control header. Only a
        // conditional or loop can supply its corresponding nested lists.
        unsafe {
            node = pectin_sample_inline_cf_node_next(current).cast();
            let raw = current.cast();
            list.push(match (*current).kind {
                0 => block(raw),
                1 => Node::If(
                    Control::predicate(current).index(),
                    nodes(pectin_sample_inline_if_first_then_block(raw)),
                    nodes(pectin_sample_inline_if_first_else_block(raw)),
                ),
                2 => Node::Loop(nodes(pectin_sample_inline_loop_first_block(raw))),
                _ => unreachable!("unexpected control node"),
            });
        }
    }
    list
}

/// # Safety
/// Retain the indexed intrinsic and every operand for the duration of this read.
unsafe fn intrinsic(raw: Ptr, dst: usize, mut count: usize) -> Instruction {
    // SAFETY: The opcode name and generated presence check select the
    // valid indices. Only the first three operands enter the interpreter.
    unsafe {
        let inputs = Inputs::new(raw);
        let name = inputs.name();
        if name == b"barrier" {
            return Instruction::Barrier(pectin_sample_inline_intrinsic_execution_scope(raw) >= 4);
        }
        let mut src = [0; 3];
        for (slot, source) in src.iter_mut().zip(inputs.values()) {
            *slot = source.index();
        }
        if name == b"store_ssbo" {
            count = inputs.value(0).shape().0.into();
        }
        let base = if pectin_sample_inline_intrinsic_has_base(raw) {
            pectin_sample_inline_intrinsic_base(raw) as u32
        } else {
            0
        };
        let iadd = name == b"shared_atomic" && pectin_sample_inline_intrinsic_atomic_op(raw) == 0;
        Instruction::Intrinsic(Intrinsic {
            name,
            dst,
            count,
            src,
            base,
            iadd,
        })
    }
}

/// # Safety
/// Retain the indexed block and all of its instructions until the shader
/// drops. In particular, phi resolution may revisit the original lists.
unsafe fn block(node: Ptr) -> Node {
    let mut phis = Vec::new();
    let mut code = Vec::new();
    // SAFETY: The immutable block owns its original instruction list.
    // Tags and the generated result lookup determine each concrete layout.
    unsafe {
        let mut next = first_instruction(node);
        while !next.is_null() {
            let raw = next;
            next = next_instruction(raw);
            let tag = instruction::tag(raw);
            if matches!(tag, 1 | 7) {
                continue; // deref or undef
            }
            let (dst, count) = nir_instr_def(raw)
                .map(|def| (def.index(), usize::from(def.shape().0)))
                .unwrap_or_default();
            code.push(match tag {
                0 => Instruction::Alu(Alu::read(raw, dst, count)),
                instruction::INTRINSIC => intrinsic(raw, dst, count),
                5 => {
                    let values = (&raw const (*raw.cast::<Constant>()).values).cast::<Number>();
                    Instruction::Constant(dst, core::slice::from_raw_parts(values, count).into())
                }
                6 => Instruction::Jump(match (*raw.cast::<JumpInstruction>()).kind {
                    3 => Jump::Break,
                    4 => Jump::Continue,
                    _ => Jump::Other,
                }),
                8 => {
                    phis.push(Phi { phi: raw, dst });
                    continue;
                }
                _ => {
                    eprintln!("cannot run instruction type {tag}");
                    std::process::exit(1);
                }
            });
        }
    }
    Node::Block(node, phis, code)
}
