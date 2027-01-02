//! Specialize two independent clones of the original module and compare
//! their exact IR before LLVM has a chance to optimize either one.
use super::{
    Constants, Handle, LIMIT, LLVMDisposeMessage, LLVMGetNamedMetadataNumOperands,
    LLVMGetNamedMetadataOperands, Module, Value, WIDTH, specialize,
};
use crate::storage::diagnostic;
use core::ffi::{CStr, c_char};
use core::marker::PhantomData;
use core::mem::MaybeUninit;
use core::ptr::null_mut;
use std::vec;
use std::vec::Vec;

mod reference;

// SAFETY: The LLVM-C clone owns its module and borrows the input context.
// LLVM prints an owned, terminated message, and retains metadata nodes.
unsafe extern "C" {
    fn LLVMCloneModule(source: Handle) -> Handle;
    fn LLVMPrintModuleToString(module: Handle) -> *mut c_char;
    fn LLVMAddNamedMetadataOperand(module: Handle, name: *const c_char, node: Handle);
}

const CONSTANTS: &CStr = c"air.function_constants";

struct CopyOf<'m>(Module, PhantomData<&'m Module>);

impl<'m> CopyOf<'m> {
    fn new(source: &'m Module) -> Self {
        // SAFETY: The original context outlives the clone. Module's Drop
        // disposes the clone only, leaving the original buffer and context.
        let module = unsafe { LLVMCloneModule(source.module) };
        assert!(!module.is_null());
        Self(
            Module {
                module,
                buffer: null_mut(),
                context: null_mut(),
            },
            PhantomData,
        )
    }
}

fn count(module: &Module, name: &CStr) -> usize {
    // SAFETY: The module is live for this named metadata lookup.
    unsafe { LLVMGetNamedMetadataNumOperands(module.module, name.as_ptr()) as usize }
}

fn nodes<'m>(module: &'m Module, name: &CStr, limit: usize) -> Vec<Value<'m>> {
    let len = count(module, name);
    assert!(len <= limit);
    let mut nodes = vec![Value::default(); len];
    // SAFETY: The module cannot change between measuring and copying the
    // pointer array. All returned nodes borrow the same module.
    unsafe {
        LLVMGetNamedMetadataOperands(module.module, name.as_ptr(), nodes.as_mut_ptr().cast())
    };
    nodes
}

fn compare_predicates(module: &Module) {
    for node in nodes(module, c"test.predicates", 8) {
        let ops = reference::operands(node, 16);
        for &value in &ops {
            let expected = reference::expression(value);
            let actual = specialize::integer_expression(value);
            assert_eq!(expected.is_some(), actual.is_some());
            assert_eq!(expected.unwrap_or(41), actual.unwrap_or(41));
        }
        for at in 0..2 {
            let mut expected = ops.clone();
            let mut actual = ops.clone();
            let present = reference::predicate(&mut expected, at);
            let result = specialize::predicate(&mut actual, at);
            assert_eq!(present, result.map(|(present, _)| present));
            let len = result.map_or(ops.len(), |(_, len)| len);
            assert_eq!(expected.len(), len);
            assert!(expected == actual[..len]);
        }
    }
}

fn compare_constants(module: &Module, constants: Option<&Constants>) {
    let mut expected = CopyOf::new(module);
    let mut actual = CopyOf::new(module);
    let mut expected_mask = [0; 2];
    let result = reference::apply(&mut expected.0, constants, &mut expected_mask);
    let mut declared = [0; 2];
    let mut error = [0; 256];
    let ok = actual.0.specialize(constants, &mut declared, || {
        // SAFETY: This diagnostic is the only writer to the error buffer
        // and is dropped before this call returns.
        unsafe { diagnostic(error.as_mut_ptr().cast(), error.len()) }
    });
    assert_eq!(result.is_ok(), ok);
    assert_eq!(expected_mask, declared);
    if ok {
        compare_predicates(&actual.0);
    }
    let mut expected_error = result.err().unwrap_or_default();
    expected_error.truncate(255);
    assert_eq!(
        expected_error,
        CStr::from_bytes_until_nul(&error).unwrap().to_bytes()
    );
    assert_eq!(
        reference::evaluated(&expected.0),
        actual.0.static_init_evaluated()
    );
    // SAFETY: The two immutable modules are live. Each LLVM message is
    // NUL-terminated and released once, before either clone drops.
    unsafe {
        let left = LLVMPrintModuleToString(expected.0.module);
        let right = LLVMPrintModuleToString(actual.0.module);
        assert_eq!(CStr::from_ptr(left), CStr::from_ptr(right));
        LLVMDisposeMessage(right);
        LLVMDisposeMessage(left);
    }
}

pub(in crate::llvm::ir) fn compare(module: &Module) -> usize {
    compare_constants(module, None);
    if count(module, CONSTANTS) == 0 {
        return 1;
    }
    // Signed zero, subnormal, infinity and NaN payloads in packed half precision.
    let halves = [
        0x8000u16, 0x0001, 0x83ff, 0x3c00, 0x7c00, 0xfc00, 0x7c01, 0xfe12,
    ];
    let mut values = Constants {
        set: [0; LIMIT / 64],
        value: [MaybeUninit::new([0; WIDTH]); LIMIT],
    };
    let mut row = [0; WIDTH];
    for (chunk, number) in row.as_chunks_mut::<2>().0.iter_mut().zip(halves) {
        chunk.copy_from_slice(&number.to_le_bytes());
    }
    for i in (0..LIMIT).step_by(2) {
        values.set[i / 64] |= 1 << (i % 64);
        values.value[i].write(row);
    }
    compare_constants(module, Some(&values));
    values.set.fill(u64::MAX);
    values.value.fill(MaybeUninit::new([0xff; WIDTH]));
    compare_constants(module, Some(&values));

    let invalid = count(module, c"test.invalid");
    assert!(invalid <= 8);
    for i in 0..invalid {
        let copy = CopyOf::new(module);
        let node = nodes(&copy.0, c"test.invalid", 8)[i];
        // SAFETY: Only the fresh clone changes. The new operand is a
        // metadata node from that clone and the name is terminated.
        unsafe { LLVMAddNamedMetadataOperand(copy.0.module, CONSTANTS.as_ptr(), node.0) };
        compare_constants(&copy.0, Some(&values));
    }
    3 + invalid
}
