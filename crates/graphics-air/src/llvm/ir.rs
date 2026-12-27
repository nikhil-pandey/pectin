//! LLVM queries for air_analysis.h. Only specialize edits the borrowed module.

use super::{
    Handle, LLVMGetIntTypeWidth, LLVMGetOperand, LLVMIsAConstantExpr, LLVMIsAFunction, LLVMTypeOf,
    Value,
};
use crate::air2nir::analysis;
use core::ffi::{c_char, c_int};
use core::iter::from_fn;
use core::marker::PhantomData;
use core::ptr::{null, null_mut};

pub(crate) mod constants;
pub(crate) mod flow;
pub(crate) mod gep;
pub(crate) mod specialize;
pub(crate) mod texture;

// SAFETY: llvm-c/Core.h uses borrowed opaque pointers for all handles.
// air_analysis.h checks LLVMTypeKind, LLVMOpcode and LLVMLinkage against
// the driver's headers. LLVMBool and the operand count are C int.
unsafe extern "C" {
    fn LLVMGetTypeKind(ty: Handle) -> u32;
    fn LLVMGetVectorSize(ty: Handle) -> u32;
    fn LLVMGetAggregateElement(value: Handle, index: u32) -> Handle;
    fn LLVMGetElementType(ty: Handle) -> Handle;
    fn LLVMGetPointerAddressSpace(ty: Handle) -> u32;
    fn LLVMGetFirstBasicBlock(function: Handle) -> Handle;
    fn LLVMGetNextBasicBlock(block: Handle) -> Handle;
    fn LLVMGetFirstInstruction(block: Handle) -> Handle;
    fn LLVMGetNextInstruction(inst: Handle) -> Handle;
    fn LLVMGetInstructionOpcode(inst: Handle) -> u32;
    fn LLVMGetNumOperands(inst: Handle) -> c_int;
    fn LLVMGetCalledValue(inst: Handle) -> Handle;
    fn LLVMGetFirstUse(value: Handle) -> Handle;
    fn LLVMGetNextUse(usage: Handle) -> Handle;
    fn LLVMGetUser(usage: Handle) -> Handle;
    fn LLVMIsAInstruction(value: Handle) -> Handle;
    fn LLVMIsAConstantPointerNull(value: Handle) -> Handle;
    fn LLVMIsAConstantFP(value: Handle) -> Handle;
    fn LLVMConstRealGetDouble(value: Handle, lossy: *mut c_int) -> f64;
    fn LLVMIsAConstantAggregateZero(value: Handle) -> Handle;
    fn LLVMIsNull(value: Handle) -> c_int;
    fn LLVMIsAUndefValue(value: Handle) -> Handle;
    fn LLVMIsAPoisonValue(value: Handle) -> Handle;
    fn LLVMIsAArgument(value: Handle) -> Handle;
    fn LLVMIsAGlobalVariable(value: Handle) -> Handle;
    fn LLVMIsAMemSetInst(value: Handle) -> Handle;
    fn LLVMIsAMemCpyInst(value: Handle) -> Handle;
    fn LLVMIsAMemMoveInst(value: Handle) -> Handle;
    fn LLVMIsGlobalConstant(global: Handle) -> c_int;
    fn LLVMGetInitializer(global: Handle) -> Handle;
    fn LLVMIsExternallyInitialized(global: Handle) -> c_int;
    fn LLVMGetLinkage(global: Handle) -> u32;
}

// LLVMOpcode and LLVMLinkage from llvm-c/Core.h.
pub(crate) mod opcode {
    pub const RETURN: u32 = 1;
    pub const SWITCH: u32 = 3;
    pub const UNREACHABLE: u32 = 7;
    pub const ADD: u32 = 8;
    pub const FADD: u32 = 9;
    pub const SUB: u32 = 10;
    pub const FSUB: u32 = 11;
    pub const MUL: u32 = 12;
    pub const FMUL: u32 = 13;
    pub const UDIV: u32 = 14;
    pub const SDIV: u32 = 15;
    pub const FDIV: u32 = 16;
    pub const UREM: u32 = 17;
    pub const SREM: u32 = 18;
    pub const FREM: u32 = 19;
    pub const SHL: u32 = 20;
    pub const LSHR: u32 = 21;
    pub const ASHR: u32 = 22;
    pub const AND: u32 = 23;
    pub const OR: u32 = 24;
    pub const XOR: u32 = 25;
    pub const LOAD: u32 = 27;
    pub const STORE: u32 = 28;
    pub const GET_ELEMENT_PTR: u32 = 29;
    pub const TRUNC: u32 = 30;
    pub const ZEXT: u32 = 31;
    pub const SEXT: u32 = 32;
    pub const FP_TO_UI: u32 = 33;
    pub const FP_TO_SI: u32 = 34;
    pub const UI_TO_FP: u32 = 35;
    pub const SI_TO_FP: u32 = 36;
    pub const FP_TRUNC: u32 = 37;
    pub const FP_EXT: u32 = 38;
    pub const BITCAST: u32 = 41;
    pub const ICMP: u32 = 42;
    pub const FCMP: u32 = 43;
    pub const PHI: u32 = 44;
    pub const CALL: u32 = 45;
    pub const SELECT: u32 = 46;
    pub const EXTRACT_ELEMENT: u32 = 50;
    pub const INSERT_VALUE: u32 = 54;
    pub const ADDR_SPACE_CAST: u32 = 60;
    pub const FNEG: u32 = 66;
    pub const FREEZE: u32 = 68;
    pub const UNCOND_BR: u32 = 70;
    pub const COND_BR: u32 = 71;
}

pub(crate) mod linkage {
    pub const EXTERNAL: u32 = 0;
    pub const LINK_ONCE_ODR: u32 = 3;
    pub const WEAK_ODR: u32 = 6;
    pub const INTERNAL: u32 = 8;
    pub const PRIVATE: u32 = 9;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scalar {
    Half,
    Float,
    Integer(u32),
    Pointer(u32),
    Other,
}

pub(crate) struct Type {
    pub components: u32,
    pub scalar: Scalar,
}

/// # Safety
/// `ty` must be a live LLVMTypeRef for the duration of this query.
unsafe fn read_type(mut ty: Handle) -> Type {
    // SAFETY: Only query fixed vector dimensions and elements on a fixed
    // vector. LLVM owns the element type for the same lifetime as the vector.
    // Each scalar query is guarded by its corresponding LLVMTypeKind.
    unsafe {
        let mut components = 1;
        if LLVMGetTypeKind(ty) == 13 {
            components = LLVMGetVectorSize(ty);
            ty = LLVMGetElementType(ty);
        }
        let scalar = match LLVMGetTypeKind(ty) {
            1 => Scalar::Half,
            2 => Scalar::Float,
            8 => Scalar::Integer(LLVMGetIntTypeWidth(ty)),
            12 => Scalar::Pointer(LLVMGetPointerAddressSpace(ty)),
            _ => Scalar::Other,
        };
        Type { components, scalar }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Instruction<'m> {
    value: Value<'m>,
}

pub(crate) enum PointerSource<'m> {
    Null,
    Undef,
    ArgumentOrConstant,
    Instruction(Instruction<'m>),
    Other,
}

impl<'m> Value<'m> {
    pub(crate) fn constant_element(self, index: u32) -> Option<Self> {
        if !self.is_vector() || !self.constant() {
            return None;
        }
        // SAFETY: This is a fixed constant vector. Check the index before
        // borrowing the element, which LLVM can report as unavailable.
        unsafe {
            if index >= LLVMGetVectorSize(LLVMTypeOf(self.0)) {
                return None;
            }
            let element = LLVMGetAggregateElement(self.0, index);
            (!element.is_null()).then_some(Self(element, self.1))
        }
    }

    pub(crate) fn constant_float(self) -> Option<f64> {
        // SAFETY: Convert only a verified floating-point constant, giving
        // LLVM a temporary writable LLVMBool for its conversion status.
        unsafe {
            if !self.present() || LLVMIsAConstantFP(self.0).is_null() {
                return None;
            }
            Some(LLVMConstRealGetDouble(self.0, &mut 0))
        }
    }

    pub(crate) fn undef_or_poison(self) -> bool {
        // SAFETY: Both class queries accept every live value.
        self.present()
            && unsafe {
                !LLVMIsAUndefValue(self.0).is_null() || !LLVMIsAPoisonValue(self.0).is_null()
            }
    }

    pub(crate) fn aggregate_zero(self) -> bool {
        // SAFETY: The class query accepts every live value.
        self.present() && !unsafe { LLVMIsAConstantAggregateZero(self.0) }.is_null()
    }

    pub(crate) fn null_constant(self) -> bool {
        // SAFETY: LLVMIsNull expects a live constant.
        self.aggregate_zero() || (self.constant() && unsafe { LLVMIsNull(self.0) != 0 })
    }

    pub(crate) fn pointer_source(self) -> PointerSource<'m> {
        if !self.present() {
            return PointerSource::Other;
        }
        // SAFETY: These LLVMIsA queries accept every live value. Only the
        // checked instruction case produces an Instruction handle.
        unsafe {
            if !LLVMIsAConstantPointerNull(self.0).is_null() {
                PointerSource::Null
            } else if self.undef_or_poison() {
                PointerSource::Undef
            } else if !LLVMIsAArgument(self.0).is_null()
                || !LLVMIsAGlobalVariable(self.0).is_null()
                || !LLVMIsAConstantExpr(self.0).is_null()
            {
                PointerSource::ArgumentOrConstant
            } else if !LLVMIsAInstruction(self.0).is_null() {
                PointerSource::Instruction(Instruction { value: self })
            } else {
                PointerSource::Other
            }
        }
    }

    pub(crate) fn value_type(self) -> Option<Type> {
        // SAFETY: A live value's type belongs to its context.
        self.present()
            .then(|| unsafe { read_type(LLVMTypeOf(self.0)) })
    }

    pub(crate) fn scalar(self) -> Scalar {
        self.value_type().map_or(Scalar::Other, |ty| ty.scalar)
    }

    pub(crate) fn instructions(self) -> impl Iterator<Item = Instruction<'m>> {
        // SAFETY: Check for a live function before asking for its block list.
        let mut block = unsafe {
            if self.present() && !LLVMIsAFunction(self.0).is_null() {
                LLVMGetFirstBasicBlock(self.0)
            } else {
                null_mut()
            }
        };
        let mut inst: Handle = null_mut();
        from_fn(move || {
            // SAFETY: All non-null cursors come from LLVM's iterators. The
            // cursor advances before yielding. Specialization may erase
            // only the just-yielded instruction, preserving both cursors.
            unsafe {
                while inst.is_null() {
                    if block.is_null() {
                        return None;
                    }
                    inst = LLVMGetFirstInstruction(block);
                    block = LLVMGetNextBasicBlock(block);
                }
                let current = inst;
                inst = LLVMGetNextInstruction(inst);
                Some(Instruction {
                    value: Value(current, PhantomData),
                })
            }
        })
    }

    pub(crate) fn instruction_users(self) -> impl Iterator<Item = Instruction<'m>> {
        let mut usage = if self.present() {
            // SAFETY: The live value owns its use list for this borrow.
            unsafe { LLVMGetFirstUse(self.0) }
        } else {
            null_mut()
        };
        from_fn(move || {
            // SAFETY: The list is immutable. Every non-null use identifies a
            // live user, which can also be a constant rather than an instruction.
            unsafe {
                while !usage.is_null() {
                    let user = LLVMGetUser(usage);
                    usage = LLVMGetNextUse(usage);
                    if !LLVMIsAInstruction(user).is_null() {
                        return Some(Instruction {
                            value: Value(user, PhantomData),
                        });
                    }
                }
                None
            }
        })
    }
}

impl<'m> Instruction<'m> {
    pub(crate) fn value(self) -> Value<'m> {
        self.value
    }

    pub(crate) fn opcode(self) -> u32 {
        // SAFETY: Instruction is constructed only for verified LLVM instructions.
        unsafe { LLVMGetInstructionOpcode(self.value.0) }
    }

    pub(crate) fn operands(self) -> impl Iterator<Item = Value<'m>> {
        // SAFETY: LLVM instructions are Users and expose an operand count.
        let count = unsafe { LLVMGetNumOperands(self.value.0) };
        (0..count).map(move |i| {
            // SAFETY: The module is immutable and the index is in range.
            let operand = unsafe { LLVMGetOperand(self.value.0, i as u32) };
            Value(operand, PhantomData)
        })
    }

    pub(crate) fn callee_name(self) -> &'m [u8] {
        if self.opcode() != opcode::CALL {
            return b"";
        }
        // SAFETY: The instruction is a call and the callee borrows its module.
        let callee: Value<'m> = Value(unsafe { LLVMGetCalledValue(self.value.0) }, PhantomData);
        // The C queries compare names as strings, even for embedded NULs.
        let bytes = callee.name().unwrap_or_default();
        bytes.split(|&b| b == 0).next().unwrap_or_default()
    }

    pub(crate) fn is_memory_intrinsic(self) -> bool {
        // SAFETY: These type inquiries accept every live instruction.
        unsafe {
            !LLVMIsAMemSetInst(self.value.0).is_null()
                || !LLVMIsAMemCpyInst(self.value.0).is_null()
                || !LLVMIsAMemMoveInst(self.value.0).is_null()
        }
    }
}

/// # Safety
/// Supply a live LLVMTypeRef and three separate, aligned, writable outputs
/// as in air2nir.c. The outputs may be uninitialized.
// SAFETY: Sole definition of mf_air_type_shape in air_analysis.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_type_shape(
    ty: Handle,
    int64: bool,
    components: *mut u32,
    bits: *mut u32,
    is_float: *mut bool,
) -> bool {
    // SAFETY: The caller keeps the type alive throughout the query.
    let ty = unsafe { read_type(ty) };
    // SAFETY: This output is always written, including for aggregate types.
    unsafe { components.write(ty.components) };
    let Some(shape) = analysis::shape(ty.scalar, int64) else {
        return false;
    };
    // SAFETY: Both slots are writable and distinct. Do not read their
    // previous values or overwrite caller defaults on non-numeric types.
    unsafe {
        bits.write(shape.bits);
        is_float.write(shape.is_float);
    }
    shape.supported()
}

/// # Safety
/// Supply a live LLVMTypeRef for the call.
// SAFETY: Sole definition of mf_air_raw_bits in air_analysis.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_raw_bits(ty: Handle) -> u32 {
    // SAFETY: The caller keeps the type alive for the query.
    analysis::raw_bits(unsafe { read_type(ty) })
}

/// # Safety
/// Supply a function from a module held live and immutable for the call.
// SAFETY: Sole definition of mf_air_uses_int64 in air_analysis.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_uses_int64(function: Value<'_>) -> bool {
    analysis::uses_int64(function)
}

/// # Safety
/// Supply a function from a module held live and immutable for the call.
// SAFETY: Sole definition of mf_air_stores_device_memory in air_analysis.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_stores_device_memory(function: Value<'_>) -> bool {
    analysis::stores_device_memory(function)
}

/// # Safety
/// Supply a live LLVM global variable whose module stays immutable for the call.
// SAFETY: Sole definition of mf_air_global_is_fixed_table in air_analysis.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_global_is_fixed_table(global: Handle) -> bool {
    // SAFETY: air2nir.c verifies LLVMIsAGlobalVariable before calling. All
    // four queries take a borrowed global variable and leave it untouched.
    unsafe {
        analysis::global_is_fixed_table(
            LLVMIsGlobalConstant(global) != 0,
            !LLVMGetInitializer(global).is_null(),
            LLVMIsExternallyInitialized(global) != 0,
            LLVMGetLinkage(global),
        )
    }
}

/// # Safety
/// Supply a live LLVM value and keep its module immutable for the call.
// SAFETY: Sole definition of mf_air_sqrt_feeds_compare in air_analysis.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_sqrt_feeds_compare(root: Value<'_>) -> bool {
    analysis::sqrt_feeds_compare(root)
}

/// # Safety
/// Supply a pointer value from a module held live and immutable for the
/// call. The returned string, when present, has static lifetime.
// SAFETY: Sole definition of mf_air_opaque_use in air_analysis.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_opaque_use(pointer: Value<'_>) -> *const c_char {
    analysis::opaque_use(pointer, 0).map_or(null(), |name| name.as_ptr())
}

use crate::air2nir::interface::{self, Binding};

const _: () = {
    assert!(size_of::<Binding>() == 72 && align_of::<Binding>() == 8);
    assert!(core::mem::offset_of!(Binding, address_space) == 24);
    assert!(core::mem::offset_of!(Binding, index) == 48);
    assert!(core::mem::offset_of!(Binding, present) == 60);
    assert!(core::mem::offset_of!(Binding, has_clip_count) == 70);
};

/// # Safety
/// Supply an argument list borrowed from a live immutable module.
// SAFETY: Sole definition of mf_air_per_sample in air_analysis.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_per_sample(args: Value<'_>) -> bool {
    interface::per_sample(args)
}

// SAFETY: air2nir.c borrows one decoded interface record at a time. Its
// value table and Mesa builder are exclusive to the current translation.
unsafe extern "C" {
    fn pectin_air_input(ctx: Handle, function: Handle, binding: &Binding<'_>) -> bool;
    fn pectin_air_output(
        ctx: Handle,
        ret: Handle,
        vars: Handle,
        index: u32,
        binding: &Binding<'_>,
    ) -> bool;
}

/// # Safety
/// Supply a live function, stage metadata from its module, an exclusive
/// translation context and its zeroed output slots. The optional return
/// type is null for void. The native output table has MAX_AGG entries.
// SAFETY: Sole definition of mf_air_bind_interface in air_analysis.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_bind_interface(
    ctx: Handle,
    function: Handle,
    inputs: Value<'_>,
    ret: Handle,
    outputs: Value<'_>,
    vars: Handle,
) -> bool {
    let mut entries = [Value::default(); super::MAX_OPS];
    for node in inputs.record(&mut entries) {
        if node.count() < 2 {
            continue;
        }
        let Some(input) = interface::binding(*node, false) else {
            return false;
        };
        // SAFETY: Input handles borrow this function's immutable module.
        if !unsafe { pectin_air_input(ctx, function, &input) } {
            return false;
        }
    }
    if !ret.is_null() {
        for (index, node) in outputs.record(&mut entries).iter().take(24).enumerate() {
            let Some(output) = interface::binding(*node, true) else {
                return false;
            };
            // SAFETY: The bounded prefix fits the caller's output array.
            if !unsafe { pectin_air_output(ctx, ret, vars, index as u32, &output) } {
                return false;
            }
        }
    }
    true
}

/// # Safety
/// The metadata borrows a live module and the four in/out arguments
/// refer to disjoint initialized fields. Error storage is writable.
// SAFETY: Sole definition of mf_air_tile_members in air_analysis.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_tile_members(
    members: Value<'_>,
    offsets: &mut [u32; 8],
    targets: &mut [u32; 8],
    count: &mut u32,
    mask: &mut u32,
    error: &mut core::mem::MaybeUninit<interface::TileError>,
) -> bool {
    const {
        assert!(size_of::<interface::TileError>() == 24);
        assert!(core::mem::offset_of!(interface::TileError, index) == 16);
    }
    match interface::tile_members(members, offsets, targets, count, mask) {
        Ok(()) => true,
        Err(reason) => {
            error.write(reason);
            false
        }
    }
}
