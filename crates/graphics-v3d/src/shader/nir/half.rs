//! V3D half conversion and width selection from mfv3d_shader_abi.c at a8e4c407.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_defines.h}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{
    Definition, Nir, NirMetadata, NirOptimization, NirPass, Operand, Raw, traversal::Instruction,
};
use core::ffi::{CStr, c_char};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::slice;

const ALU: u8 = 0;
const LOAD_CONST: u8 = 5;
const OPCODES: usize = 452;
const EXACT: u8 = 56; // nir_fp_exact
// The two integer wrap flags precede Mesa's six floating-point controls.
const FP_SHIFT: u32 = 2;

#[repr(C)]
struct Operation {
    instruction: Instruction,
    def: Definition,
    opcode: u32,
    control: u8,
}

#[repr(C)]
struct Source {
    operand: Operand,
    swizzle: [MaybeUninit<u8>; 16],
}

#[repr(C)]
struct Opcode {
    name: *const c_char,
    inputs: u8,
    output_size: u8,
    output_type: u8,
    _sizes: [u8; 16],
    input_types: [u8; 16],
    _properties: [MaybeUninit<u8>; 6],
    valid_controls: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Scalar {
    def: *mut Definition,
    component: u32,
}

#[repr(C)]
struct HalfOps {
    scalar_float: unsafe extern "C" fn(Scalar) -> f64,
    source: unsafe extern "C" fn(Scalar, u32) -> Scalar,
    to_half: unsafe extern "C" fn(f32) -> u16,
    from_half: unsafe extern "C" fn(u16) -> f32,
}

const _: () = {
    assert!(size_of::<Operation>() == 64 && align_of::<Operation>() == 8);
    assert!(offset_of!(Operation, def) == 32 && offset_of!(Operation, opcode) == 56);
    assert!(offset_of!(Operation, control) == 60);
    assert!(size_of::<Source>() == 48 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, operand) == 0 && offset_of!(Source, swizzle) == 32);
    assert!(size_of::<Opcode>() == 56 && align_of::<Opcode>() == 8);
    assert!(offset_of!(Opcode, inputs) == 8 && offset_of!(Opcode, output_type) == 10);
    assert!(offset_of!(Opcode, output_size) == 9 && offset_of!(Opcode, input_types) == 27);
    assert!(offset_of!(Opcode, valid_controls) == 49);
    assert!(size_of::<Scalar>() == 16 && align_of::<Scalar>() == 8);
    assert!(offset_of!(Scalar, def) == 0 && offset_of!(Scalar, component) == 8);
    assert!(size_of::<HalfOps>() == 32 && align_of::<HalfOps>() == 8);
    assert!(offset_of!(HalfOps, source) == 8 && offset_of!(HalfOps, to_half) == 16);
    assert!(offset_of!(HalfOps, from_half) == 24);
};

// SAFETY: mfv3d_shader_abi.c checks the layouts against the same Mesa
// headers that supply the immutable opcode table and inline helpers.
// The bit-size pass calls its callback synchronously for each instruction.
unsafe extern "C" {
    static nir_op_infos: [Opcode; OPCODES];
    safe static pectin_half_ops: HalfOps;
    fn nir_def_instr_noninline(def: *const Definition) -> *const Instruction;
    safe static pectin_pass_nir_src_is_if: unsafe extern "C" fn(*const Operand) -> bool;
    safe static pectin_pass_nir_src_use_instr:
        unsafe extern "C" fn(*const Operand) -> *const Instruction;
}

/// Use the same architecture-specific Mesa conversion for NIR constants
/// and for sampler LOD limits in both compiler stages.
pub fn half_to_float(bits: u16) -> f32 {
    // SAFETY: The immutable inline helper accepts all 16-bit encodings.
    unsafe { (pectin_half_ops.from_half)(bits) }
}

// Borrowed views for one synchronous callback or conversion visit. Each
// iterator keeps a separate source cursor to resume after recursive visits.
pub struct Alu<'nir>(*const Operation, PhantomData<&'nir Nir>);

impl Alu<'_> {
    /// # Safety
    /// Supply a live instruction of the borrowed shader. Its definition,
    /// operands and uses must remain unchanged for the borrow.
    unsafe fn from_instruction(instruction: *const Instruction) -> Option<Self> {
        // SAFETY: Inspect the common header before selecting the ALU layout.
        (unsafe { (*instruction).tag } == ALU).then_some(Self(instruction.cast(), PhantomData))
    }

    fn info(&self) -> &'static Opcode {
        // SAFETY: Each valid ALU stores an index into Mesa's static table.
        unsafe { &nir_op_infos[(*self.0).opcode as usize] }
    }

    /// # Safety
    /// Keep the linked instruction, its definition and all inputs of the
    /// same shader unchanged for the lifetime of this view.
    pub unsafe fn read(instruction: Raw) -> Option<Self> {
        // SAFETY: The common tag is initialized for every live instruction.
        unsafe { Self::from_instruction(instruction.cast()) }
    }

    /// # Safety
    /// Supply a live scalar ALU use in the private byte-dot shader. The
    /// requested dot opcode must have two packed words as its first inputs.
    #[cfg(native_byte_dot)]
    pub(crate) unsafe fn dot_sources(user: Raw, opcode: u32) -> Option<(Raw, Raw)> {
        let scalar = Scalar {
            def: user.cast(),
            component: 0,
        };
        // SAFETY: Mesa resolves each move chain. Check the producer's ALU
        // tag and opcode before reading the two expected dot inputs.
        unsafe {
            let first = (pectin_half_ops.source)(scalar, 0);
            let producer = Self::from_instruction(nir_def_instr_noninline(first.def))?;
            if (*producer.0).opcode != opcode {
                return None;
            }
            let left = (pectin_half_ops.source)(first, 0);
            let right = (pectin_half_ops.source)(first, 1);
            Some((left.def.cast(), right.def.cast()))
        }
    }

    pub fn input_count(&self) -> u8 {
        self.info().inputs
    }

    /// Addresses of the original nir_src records in input order. Each
    /// address belongs to this graph and expires if its instruction moves.
    pub fn input_sources(&self) -> impl Iterator<Item = Raw> {
        (0..usize::from(self.input_count())).map(|index| {
            // SAFETY: The opcode table gives the length of the flexible
            // array. Each nir_alu_src begins with its own nir_src.
            unsafe { self.0.add(1).cast::<Source>().add(index).cast_mut().cast() }
        })
    }

    /// # Safety
    /// Select an active swizzle lane for this particular opcode and input.
    /// The returned definition belongs to the same borrowed graph.
    pub unsafe fn input(&self, index: u32, component: u32) -> (Raw, u8) {
        let source = &self.sources()[index as usize];
        assert!(component < u32::from(self.definition().components));
        // SAFETY: The caller selected an initialized lane. Unused lanes
        // of this and all other inputs remain opaque.
        let swizzle = unsafe { source.swizzle[component as usize].assume_init() };
        (source.operand.def.cast(), swizzle)
    }

    pub fn name(&self) -> &'static [u8] {
        // SAFETY: The generated name is static and NUL terminated.
        unsafe { CStr::from_ptr(self.info().name) }.to_bytes()
    }

    fn definition(&self) -> &Definition {
        // SAFETY: Every ALU instruction owns an initialized definition.
        unsafe { &(*self.0).def }
    }

    fn sources(&self) -> &[Source] {
        // SAFETY: The checked header is followed by exactly num_inputs ALU
        // sources. Unused swizzle lanes and the tagged links stay opaque.
        unsafe { slice::from_raw_parts(self.0.add(1).cast(), self.info().inputs.into()) }
    }

    fn uses(&self) -> impl Iterator<Item = (Alu<'_>, &'static [u8])> {
        let head = &raw const self.definition().uses;
        let mut previous = head;
        core::iter::from_fn(move || {
            // SAFETY: These links are stable throughout each recursive walk.
            // Stop at the sentinel before recovering the enclosing operand.
            // Duplicate uses by the same instruction remain distinct.
            unsafe {
                loop {
                    let link = (*previous).next;
                    if link == head {
                        return None;
                    }
                    previous = link;
                    let src = link.byte_sub(offset_of!(Operand, link)).cast::<Operand>();
                    if pectin_pass_nir_src_is_if(src) {
                        continue;
                    }
                    let user = pectin_pass_nir_src_use_instr(src);
                    if let Some(alu) = Alu::from_instruction(user) {
                        let name = alu.name();
                        return Some((alu, name));
                    }
                }
            }
        })
    }

    // QuartzCore compares the widened result directly or through up to
    // three sign, saturate or move operations.
    fn compared(&self, depth: u8) -> bool {
        self.uses().any(|(user, op)| match op {
            b"flt" | b"fge" | b"feq" | b"fneu" | b"flt32" | b"fge32" | b"feq32" | b"fneu32" => true,
            b"fabs" | b"fneg" | b"fsat" | b"mov" if depth < 3 => user.compared(depth + 1),
            _ => false,
        })
    }
}

// Metadata used only by the partial-workgroup interpreter. A fixed-size
// result or explicitly typed lane does not select the evaluator's bit size.
#[cfg(feature = "compiler-test")]
impl Alu<'_> {
    pub fn evaluation(&self) -> (u32, u32) {
        const SIZE_MASK: u8 = 0x79;
        let info = self.info();
        let mut bits = if info.output_size == 0 && info.output_type & SIZE_MASK == 0 {
            self.definition().bits
        } else {
            0
        };
        for (source, ty) in self.sources().iter().zip(&info.input_types) {
            if bits == 0 && ty & SIZE_MASK == 0 {
                bits = source.bits();
            }
        }
        // SAFETY: This checked ALU instruction retains its operation.
        let opcode = unsafe { (*self.0).opcode };
        (opcode, if bits == 0 { 32 } else { bits.into() })
    }

    /// Return the definition, active swizzles and source channel count.
    /// Inputs can use more channels than the result, as in a dot product.
    pub fn evaluation_input(&self, index: u32) -> (Raw, [u8; 16], usize) {
        // SAFETY: Mesa nir.h declares this query for a live ALU source.
        unsafe extern "C" {
            fn nir_ssa_alu_instr_src_components(alu: *const Operation, index: u32) -> u32;
        }
        let source = &self.sources()[index as usize];
        // SAFETY: The checked source belongs to this opcode. Mesa supplies
        // its initialized prefix, which may differ from the output shape.
        let count = unsafe { nir_ssa_alu_instr_src_components(self.0, index) as usize };
        let mut swizzle = [0; 16];
        for (lane, value) in swizzle[..count].iter_mut().zip(&source.swizzle) {
            // SAFETY: Only the first count selectors are read.
            *lane = unsafe { value.assume_init() };
        }
        (source.operand.def.cast(), swizzle, count)
    }
}

impl Source {
    fn bits(&self) -> u8 {
        // SAFETY: Each live operand refers to an initialized SSA value.
        unsafe { (*self.operand.def).bits }
    }
}

// Keep Apple half rounding visible when the compiler would otherwise
// simplify f2f32(f2f16(x)) to x. An already representable half can fold.
/// # Safety
/// Supply a live scalar within the currently traversed NIR.
unsafe fn already_half(value: Scalar, depth: u32) -> bool {
    // SAFETY: Mesa resolves the owning instruction for this definition.
    let instruction = unsafe { nir_def_instr_noninline(value.def) };
    // SAFETY: The instruction is live and all instructions have a tag.
    if unsafe { (*instruction).tag } == LOAD_CONST {
        // SAFETY: Decode the active constant member and keep the original
        // double-to-float narrowing before the Mesa half round trip.
        let f = unsafe { (pectin_half_ops.scalar_float)(value) } as f32;
        // SAFETY: Both helpers accept all floating-point bit patterns.
        return f.is_nan() || unsafe { half_to_float((pectin_half_ops.to_half)(f)) == f };
    }
    // SAFETY: Recursive source walks are read-only and bounded.
    let Some(alu) = (unsafe { Alu::from_instruction(instruction) }) else {
        return false;
    };
    if depth > 6 {
        return false;
    }
    let inputs = u32::from(alu.info().inputs);
    let sources = match alu.name() {
        b"f2f32" => return alu.sources()[0].bits() == 16,
        b"unpack_half_2x16" => return true,
        b"mov" | b"fneg" | b"fabs" | b"fsat" | b"ffloor" | b"fceil" | b"ftrunc"
        | b"fround_even" | b"fmin" | b"fmax" => 0..inputs,
        b"bcsel" | b"b32csel" => 1..inputs,
        _ => return false,
    };
    for index in sources {
        // SAFETY: These operations have component-wise inputs and the
        // index is bounded by Mesa's input count. The helper chases moves.
        if !unsafe { already_half((pectin_half_ops.source)(value, index), depth + 1) } {
            return false;
        }
    }
    true
}

/// # Safety
/// The current instruction is exclusive. Its operands and use lists
/// remain stable until this visit returns.
unsafe fn mark_exact(instruction: Raw, compared: bool) -> bool {
    // SAFETY: The caller supplies a live instruction. Read only until the
    // last use of this view, then update only the packed control bits.
    let Some(alu) = (unsafe { Alu::from_instruction(instruction.cast()) }) else {
        return false;
    };
    // SAFETY: The instruction tag selects the ALU control bits.
    if unsafe { (*alu.0).control } & (EXACT << FP_SHIFT) != 0 {
        return false;
    }
    let op = alu.name();
    if !matches!(op, b"f2f16" | b"f2f16_rtne") && (compared || op != b"f2f16_rtz") {
        return false;
    }
    let source = &alu.sources()[0];
    if source.bits() != 32 {
        return false;
    }
    let convert = if compared {
        alu.uses()
            .any(|(user, op)| op == b"f2f32" && user.compared(0))
    } else {
        (0..alu.definition().components).any(|i| {
            // SAFETY: These three conversions have one initialized scalar
            // swizzle for each output component of their single source.
            let component = unsafe { source.swizzle[usize::from(i)].assume_init() };
            let scalar = Scalar {
                def: source.operand.def,
                component: component.into(),
            };
            // SAFETY: The same exclusive shader retains the source definition.
            !unsafe { already_half(scalar, 0) }
        })
    };
    if convert {
        let flags = (alu.info().valid_controls & EXACT) << FP_SHIFT;
        // SAFETY: The read-only walk is complete. Update just the valid
        // floating-point control bits of this live instruction.
        unsafe { (*instruction.cast::<Operation>()).control |= flags };
    }
    convert
}

fn floating(ty: u8) -> bool {
    ty & 0x86 == 128
}

/// # Safety
/// Mesa supplies one live instruction for the duration of this callback.
pub(super) unsafe extern "C" fn width(instruction: *const Instruction, _data: Raw) -> u32 {
    // SAFETY: Mesa can rewrite previous operands during lowering. Read
    // this instruction's current widths only during the callback.
    let Some(alu) = (unsafe { Alu::from_instruction(instruction) }) else {
        return 0;
    };
    let info = alu.info();
    let mut half = floating(info.output_type) && alu.definition().bits == 16;
    for (source, &ty) in alu.sources().iter().zip(&info.input_types) {
        half |= floating(ty) && source.bits() == 16;
    }
    if half { half_alu_width(alu.name()) } else { 0 }
}

/// # Safety
/// Keep this shader valid and exclusive through all three passes.
pub(super) unsafe fn lower(shader: Raw) {
    let exact = NirPass::Instructions(NirMetadata::All);
    // SAFETY: The two Rust traversals surround Mesa's synchronous
    // bit-size lowering, which calls width only on live instructions.
    unsafe {
        exact.run(shader, |_, instruction| mark_exact(instruction, false));
        NirOptimization::WidenHalf.run(shader);
        exact.run(shader, |_, instruction| mark_exact(instruction, true));
    }
}

// Keep V3D 7.1's seven native operations plus moves and conversions.
fn half_alu_width(name: &[u8]) -> u32 {
    match name {
        b"fadd"
        | b"fsub"
        | b"fmul"
        | b"fmin"
        | b"fmax"
        | b"fabs"
        | b"fneg"
        | b"mov"
        | b"vec2"
        | b"vec3"
        | b"vec4"
        | b"vec5"
        | b"vec8"
        | b"vec16"
        | b"b2i8"
        | b"b2f16"
        | b"b2i16"
        | b"b2f32"
        | b"b2i32"
        | b"f2f16"
        | b"f2f16_rtne"
        | b"f2f16_rtz"
        | b"f2f32"
        | b"f2i32"
        | b"f2u32"
        | b"i2i8"
        | b"i2i16"
        | b"i2f16"
        | b"i2f32"
        | b"i2i32"
        | b"u2u8"
        | b"u2u16"
        | b"u2f16"
        | b"u2f32"
        | b"u2u32"
        | b"pack_32_2x16_split"
        | b"pack_32_4x8_split"
        | b"pack_half_2x16_split" => 0,
        _ => 32,
    }
}
