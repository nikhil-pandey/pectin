//! The interpreter borrows one private Mesa 26.3.2 NIR tree per captured
//! pipeline. See src/compiler/nir/{nir.h,nir_constant_expressions.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::super::nir;
use super::Dimensions;
use core::ffi::{CStr, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;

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

#[repr(C)]
struct View {
    data: Ptr,
    kind: u32,
    dst: u32,
    count: u32,
    argument: u32,
    src: [u32; 3],
    detail: u32,
}

const _: () = {
    assert!(size_of::<Number>() == 8 && align_of::<Number>() == 8);
    assert!(size_of::<View>() == 40 && offset_of!(View, kind) == 8);
    assert!(offset_of!(View, src) == 24 && offset_of!(View, detail) == 36);
};

// SAFETY: compiler_abi.c verifies the NIR constants and view layout. It
// lends raw node and instruction pointers belonging to the same clone.
// nir_eval_const_opcode consumes arrays of nir_const_value synchronously.
unsafe extern "C" {
    fn pectin_group_clone(shader: Ptr) -> Ptr;
    fn pectin_group_entry(shader: Ptr, size: &mut [u16; 3], defs: &mut u32) -> Ptr;
    fn pectin_group_node(
        node: Ptr,
        kind: &mut u32,
        condition: &mut u32,
        first: &mut Ptr,
        second: &mut Ptr,
    ) -> Ptr;
    fn pectin_group_instr(instr: Ptr, view: *mut View) -> Ptr;
    fn pectin_group_phi(phi: Ptr, from: Ptr) -> u32;
    fn pectin_group_input(
        alu: Ptr,
        i: u32,
        count: &mut u32,
        bits: &mut u32,
        swizzle: &mut [u8; 16],
    ) -> u32;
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
        let mut size = [0; 3];
        let mut defs = 0;
        // SAFETY: The private clone owns each expression through Drop.
        // Index SSA after lowering and folding, before counting grid reads.
        unsafe {
            let root = pectin_group_clone(shader);
            let limits = nir::grid_reads(root);
            let entry = pectin_group_entry(root, &mut size, &mut defs);
            Self {
                root,
                size: size.map(u32::from),
                defs: defs as usize,
                body: nodes(entry),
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
        unsafe { pectin_group_phi(self.phi, from) as usize }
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
    unsafe fn read(view: &View) -> Self {
        let mut bits = if view.detail == 0 { view.src[1] } else { 0 };
        let mut inputs = Vec::new();
        for i in 0..view.src[0] {
            let (mut count, mut width) = (0, 0);
            let mut swizzle = [0; 16];
            // SAFETY: The opcode supplies this source. The copy covers at
            // most NIR_MAX_VEC_COMPONENTS active swizzles.
            let source =
                unsafe { pectin_group_input(view.data, i, &mut count, &mut width, &mut swizzle) };
            if bits == 0 {
                bits = width;
            }
            inputs.push(Input {
                source: source as usize,
                swizzle,
                count: count as usize,
            });
        }
        Self {
            opcode: view.argument,
            dst: view.dst as usize,
            components: view.count,
            bits: if bits == 0 { 32 } else { bits },
            inputs,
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
        let current = node;
        let (mut kind, mut condition) = (0, 0);
        let (mut first, mut second) = (ptr::null_mut(), ptr::null_mut());
        // SAFETY: A block lends its first instruction. Ifs and loops lend
        // the first control-flow nodes of their child lists.
        unsafe {
            node = pectin_group_node(current, &mut kind, &mut condition, &mut first, &mut second);
            list.push(match kind {
                0 => block(current, first),
                1 => Node::If(condition as usize, nodes(first), nodes(second)),
                2 => Node::Loop(nodes(first)),
                _ => unreachable!(),
            });
        }
    }
    list
}

/// # Safety
/// Retain the block and every operand through all phi and ALU queries.
unsafe fn block(node: Ptr, mut instr: Ptr) -> Node {
    let mut phis = Vec::new();
    let mut code = Vec::new();
    while !instr.is_null() {
        let mut view = MaybeUninit::uninit();
        // SAFETY: The adapter fills every field and advances within this block.
        let view = unsafe {
            instr = pectin_group_instr(instr, view.as_mut_ptr());
            view.assume_init()
        };
        let dst = view.dst as usize;
        let count = view.count as usize;
        code.push(match view.kind {
            0 => continue, // undef or deref
            1 => {
                phis.push(Phi {
                    phi: view.data,
                    dst,
                });
                continue;
            }
            2 => {
                // SAFETY: A load_const owns exactly count consecutive values.
                let values =
                    unsafe { core::slice::from_raw_parts(view.data.cast::<Number>(), count) };
                Instruction::Constant(dst, values.into())
            }
            // SAFETY: Only the ALU tag supplies this metadata.
            3 => Instruction::Alu(unsafe { Alu::read(&view) }),
            4 => Instruction::Jump(match view.argument {
                1 => Jump::Break,
                2 => Jump::Continue,
                _ => Jump::Other,
            }),
            5 => {
                // SAFETY: Mesa keeps intrinsic names in a static table.
                let name = unsafe { CStr::from_ptr(view.data.cast()) }.to_bytes();
                if name == b"barrier" {
                    Instruction::Barrier(view.detail != 0)
                } else {
                    Instruction::Intrinsic(Intrinsic {
                        name,
                        dst,
                        count,
                        src: view.src.map(|s| s as usize),
                        base: view.argument,
                        iadd: view.detail != 0,
                    })
                }
            }
            _ => {
                eprintln!("cannot run instruction type {}", view.argument);
                std::process::exit(1);
            }
        });
    }
    Node::Block(node, phis, code)
}
