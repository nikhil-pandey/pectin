//! SSA edges from graphics/compiler/mfcs_coarsen.h at d0399064.
//! Source order adapted from Mesa 26.3.2 src/compiler/nir/nir_inline_helpers.h,
//! included by src/compiler/nir/nir.h, Copyright © 2014 Connor Abbott.
//! src/compiler/list.h, Copyright © 2008, 2010 Intel Corporation.
//! src/util/list.h, Copyright 2006 VMware, Inc., Bismarck, ND. USA. All Rights Reserved.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.

use super::nodes::Jump;
use super::{Def, Edge, Flow, Instr, Shape, Site, Source};
use crate::sampling_nir::{instruction, lower::Inputs};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;
use pectin_graphics_air::compiler::TextureInstruction;
use pectin_graphics_v3d::compiler::NirAlu;

type Ptr = *mut c_void;

#[repr(C)]
pub(crate) struct Control {
    _links: [MaybeUninit<u64>; 2],
    pub(crate) kind: u32,
    pub(super) parent: *mut Control,
}

#[repr(C)]
struct Instruction {
    next: Ptr,
    previous: Ptr,
    block: *mut Control,
}

#[repr(C)]
struct Link {
    previous: *mut Link,
    next: *mut Link,
}

#[repr(C)]
pub(super) struct Operand {
    _parent: MaybeUninit<usize>,
    link: Link,
    pub(super) ssa: Ptr,
}

#[repr(C)]
struct Call {
    _instruction_and_callee: [MaybeUninit<u64>; 5],
    indirect: Operand,
    count: u32,
    params: [Operand; 0],
}

#[repr(C)]
struct MatrixCall {
    _instruction_and_layout: [MaybeUninit<u32>; 17],
    count: u32,
    params: [Operand; 0],
}

#[repr(C)]
struct Branch {
    node: Control,
    condition: Operand,
}

const _: () = {
    assert!(size_of::<Control>() == 32 && align_of::<Control>() == 8);
    assert!(offset_of!(Control, kind) == 16 && offset_of!(Control, parent) == 24);
    assert!(offset_of!(Instruction, next) == 0 && offset_of!(Instruction, previous) == 8);
    assert!(offset_of!(Instruction, block) == 16);
    assert!(size_of::<Link>() == 16 && align_of::<Link>() == 8);
    assert!(offset_of!(Link, previous) == 0 && offset_of!(Link, next) == 8);
    assert!(size_of::<Operand>() == 32 && align_of::<Operand>() == 8);
    assert!(offset_of!(Operand, link) == 8 && offset_of!(Operand, ssa) == 24);
    assert!(offset_of!(Call, indirect) == 40 && offset_of!(Call, count) == 72);
    assert!(offset_of!(Call, params) == 80);
    assert!(offset_of!(MatrixCall, count) == 68 && offset_of!(MatrixCall, params) == 72);
    assert!(offset_of!(Branch, condition) == 32);
};

// SAFETY: Mesa supplies the result lookup and distinguishes tagged
// parents. The native adapter checks prefixes, list heads and source offsets.
unsafe extern "C" {
    pub(super) safe fn abort() -> !;
    pub(crate) fn nir_instr_def<'a>(instr: Ptr) -> Option<Def<'a>>;
    safe static pectin_sample_inline_src_is_if: unsafe extern "C" fn(*mut Operand) -> bool;
    safe static pectin_sample_inline_src_use_instr: unsafe extern "C" fn(*mut Operand) -> Ptr;
    safe static pectin_sample_inline_src_use_if: unsafe extern "C" fn(*mut Operand) -> Ptr;
}

#[cfg(all(native_pipeline_test, feature = "comparison"))]
impl Control {
    /// # Safety
    /// Supply a live conditional and retain the graph through the last use.
    pub(crate) unsafe fn predicate<'a>(node: *mut Self) -> Def<'a> {
        let flow = Flow(NonNull::new(node).expect("conditional").cast(), PhantomData);
        // SAFETY: The caller holds the linked branch during this read.
        unsafe { flow.condition() }
    }
}

impl<'a> Flow<'a> {
    /// # Safety
    /// Supply a linked conditional branch and retain its condition.
    pub(super) unsafe fn condition(self) -> Def<'a> {
        let node = self.0.cast::<Control>().as_ptr();
        // SAFETY: The checked branch prefix includes a live SSA predicate.
        unsafe {
            assert_eq!((*node).kind, 1);
            Def::from_raw((*node.cast::<Branch>()).condition.ssa).expect("branch predicate")
        }
    }
}

impl<'a> Instr<'a> {
    /// # Safety
    /// Retain the instruction allocation. A removal clears the two links
    /// without releasing the object, so test them even in release builds.
    pub(super) unsafe fn attached(self) -> Self {
        let instruction = self.0.cast::<Instruction>().as_ptr();
        // SAFETY: Both links stay readable until the next Mesa cleanup.
        if unsafe { (*instruction).next.is_null() || (*instruction).previous.is_null() } {
            abort();
        }
        self
    }

    /// # Safety
    /// Hold a linked instruction until the last use of its current block.
    pub(super) unsafe fn block(self) -> *mut Control {
        // SAFETY: Every attached instruction has a live containing block.
        unsafe { (*self.attached().0.cast::<Instruction>().as_ptr()).block }
    }

    /// # Safety
    /// Hold this instruction and its definition live for the graph read.
    pub(super) unsafe fn definition(self) -> Option<Def<'a>> {
        // SAFETY: Mesa permits a null result for a definition-free instruction.
        unsafe { nir_instr_def(self.attached().0.as_ptr()) }
    }
}

impl<'a> Def<'a> {
    /// # Safety
    /// Keep the producing instruction allocated until its membership check.
    pub(super) unsafe fn producer(self) -> Instr<'a> {
        // SAFETY: Every SSA definition is embedded in its producer.
        unsafe {
            let producer = NonNull::new(self.instruction()).expect("SSA producer");
            Instr(producer, PhantomData).attached()
        }
    }

    /// # Safety
    /// Retain this definition with its original producer.
    pub(super) unsafe fn checked_shape(self) -> Shape {
        // SAFETY: Membership is checked before reading the definition.
        unsafe { self.producer() };
        let (components, bits) = self.shape();
        Shape {
            components: components.into(),
            bits: bits.into(),
        }
    }
}

// Count on the first visit, then fill the caller's exact allocation in
// source order. The graph stays unchanged across these two walks.
struct Batch<'out, 'a> {
    output: &'out mut [MaybeUninit<Edge<'a>>],
    count: usize,
}

impl Batch<'_, '_> {
    /// # Safety
    /// Supply one active source belonging to the graph being enumerated.
    unsafe fn record(&mut self, source: *mut Operand) {
        if let Some(slot) = self.output.get_mut(self.count) {
            // SAFETY: The source retains its definition, which identifies
            // its producing instruction even in a temporarily extracted list.
            unsafe {
                let src = NonNull::new(source).expect("Mesa operand");
                let def = Def::from_raw((*source).ssa).expect("source definition");
                let owner = NonNull::new(def.instruction()).expect("SSA producer");
                slot.write(Edge {
                    src: Source(src.cast(), PhantomData),
                    def,
                    site: Site::instruction(Instr(owner, PhantomData)),
                });
            }
        }
        self.count += 1;
    }

    /// # Safety
    /// Supply the flexible parameter array and its exact length.
    unsafe fn parameters(&mut self, params: *mut [Operand; 0], count: u32) {
        for index in 0..count as usize {
            // SAFETY: Both call layouts store contiguous nir_src records.
            unsafe { self.record(params.cast::<Operand>().add(index)) };
        }
    }

    /// # Safety
    /// Hold a linked instruction and all of its sources for this visit.
    unsafe fn instruction(&mut self, instr: Instr<'_>) {
        // SAFETY: Each tag selects a checked Mesa layout. The operations,
        // source counts and list links remain unchanged for the full walk.
        unsafe {
            let raw = instr.attached().0.as_ptr();
            match instruction::tag(raw) {
                0 => {
                    let alu = NirAlu::read(raw).expect("ALU instruction");
                    for source in alu.input_sources() {
                        self.record(source.cast());
                    }
                }
                1 => {
                    for source in instr.dereference_sources().into_iter().flatten() {
                        self.record(source);
                    }
                }
                2 => {
                    let call = raw.cast::<Call>();
                    if !(*call).indirect.ssa.is_null() {
                        self.record(&raw mut (*call).indirect);
                    }
                    self.parameters(&raw mut (*call).params, (*call).count);
                }
                instruction::TEXTURE => {
                    let tex = raw.cast::<TextureInstruction>();
                    for index in 0..(*tex).source_count as usize {
                        self.record((*tex).sources.add(index).cast());
                    }
                }
                instruction::INTRINSIC => {
                    for source in Inputs::new(raw).input_sources() {
                        self.record(source.cast());
                    }
                }
                5 | 7 => {} // Constants and undefined values have no inputs.
                6 => {
                    let jump = raw.cast::<Jump>();
                    if (*jump).kind == 6 {
                        self.record((&raw mut (*jump).condition).cast());
                    }
                }
                8 => {
                    for (_, source) in instr.incoming() {
                        self.record(source);
                    }
                }
                9 => {
                    let call = raw.cast::<MatrixCall>();
                    self.parameters(&raw mut (*call).params, (*call).count);
                }
                _ => abort(),
            }
        }
    }
}

/// # Safety
/// Keep every source of the site unchanged throughout the count and fill.
unsafe fn visit<'a>(site: Site<'a>, output: &mut [MaybeUninit<Edge<'a>>]) -> usize {
    let mut batch = Batch { output, count: 0 };
    // SAFETY: The site remains linked for this entire traversal.
    // A branch contributes its single condition and a loop has no operands.
    unsafe {
        if let Some(instr) = site.instr {
            batch.instruction(instr);
        } else if let Some(node) = site.node {
            let node = node.0.cast::<Control>().as_ptr();
            if (*node).kind == 1 {
                batch.record(&raw mut (*node.cast::<Branch>()).condition);
            }
        }
    }
    batch.count
}

/// # Safety
/// Borrow a live site and its entire input list without concurrent edits.
pub(super) unsafe fn operands<'a>(site: Site<'a>) -> Vec<Edge<'a>> {
    // SAFETY: Both traversals see the same sources. Only publish the
    // initialized prefix after checking the second count.
    unsafe {
        let count = visit(site, &mut []);
        let mut edges = Vec::with_capacity(count);
        if count > 0 {
            let written = visit(site, edges.spare_capacity_mut());
            assert_eq!(written, count);
            edges.set_len(written);
        }
        edges
    }
}

/// # Safety
/// Retain the definition and all of its use links without edits until the
/// iterator is discarded. A use belongs to either a branch or an instruction.
pub(super) unsafe fn uses<'a>(def: Def<'a>) -> impl Iterator<Item = Edge<'a>> {
    // SAFETY: The checked definition starts with its own list sentinel.
    unsafe { def.producer() };
    let head = def.raw().cast::<Link>();
    let mut previous = head;
    core::iter::from_fn(move || {
        // SAFETY: The previous item is the sentinel or a live source of
        // this same definition. Only actual operands have enclosing records.
        unsafe {
            let link = (*previous).next;
            if previous != head {
                debug_assert!(
                    !link.is_null() && !(*previous).previous.is_null() && link != previous
                );
            }
            if link == head {
                return None;
            }
            previous = link;
            let source = link.byte_sub(offset_of!(Operand, link)).cast::<Operand>();
            let site = if pectin_sample_inline_src_is_if(source) {
                let node =
                    NonNull::new(pectin_sample_inline_src_use_if(source)).expect("branch use");
                Site::control(Flow(node, PhantomData))
            } else {
                let instr = NonNull::new(pectin_sample_inline_src_use_instr(source))
                    .expect("instruction use");
                Site::instruction(Instr(instr, PhantomData))
            };
            Some(Edge {
                src: Source(
                    NonNull::new(source).expect("source link").cast(),
                    PhantomData,
                ),
                def,
                site,
            })
        }
    })
}

impl<'a> Source<'a> {
    /// # Safety
    /// Supply an active source and a definition that dominates its use.
    /// The current transformation holds the shader exclusively.
    pub(super) unsafe fn rewrite(self, value: Def<'a>) {
        let source = self.0.cast::<Operand>().as_ptr();
        // SAFETY: Mesa retains the source's parent and original definition.
        // Check the instruction links and both shapes before editing the use.
        unsafe {
            if !pectin_sample_inline_src_is_if(source) {
                let owner =
                    NonNull::new(pectin_sample_inline_src_use_instr(source)).expect("source use");
                Instr(owner, PhantomData).attached();
            }
            value.producer();
            let old = Def::from_raw((*source).ssa).expect("source definition");
            if old.shape() != value.shape() {
                abort();
            }
            instruction::pectin_sample_inline_src_rewrite(source.cast(), value);
        }
    }
}

impl<'a> Def<'a> {
    /// # Safety
    /// Replace a single intrinsic with a dominant value in this private
    /// shader. No handle may use the removed producer after this edit.
    pub(super) unsafe fn replace_intrinsic(self, value: Self) {
        // SAFETY: Verify both links, the old opcode and shape compatibility.
        // Mesa retains the old instruction through rewriting all its uses.
        unsafe {
            let instr = self.producer().0.as_ptr();
            value.producer();
            if instruction::tag(instr) != instruction::INTRINSIC
                || self.raw() == value.raw()
                || self.shape() != value.shape()
            {
                abort();
            }
            instruction::nir_def_rewrite_uses(self.raw(), value);
            instruction::nir_instr_remove_v(instr);
        }
    }
}

impl Instr<'_> {
    /// # Safety
    /// Remove an original store exactly once on this private shader.
    pub(super) unsafe fn remove_store(self) {
        // SAFETY: The live store has no SSA result. No operand handles
        // from this instruction are used after its removal.
        unsafe {
            if self.fields().name != b"store_deref" {
                abort();
            }
            instruction::nir_instr_remove_v(self.0.as_ptr());
        }
    }
}
