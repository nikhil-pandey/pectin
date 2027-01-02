//! AIR queries borrow the parsed module. The specialization adapter also
//! edits an exclusively borrowed module provided by the translator.
#![allow(
    unsafe_code,
    reason = "LLVM's C API exposes opaque handles, mutable IR and caller-sized operand arrays"
)]

use crate::storage::{Allocation, OutOfMemory, Storage};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::marker::PhantomData;
use core::ptr::null_mut;
use core::slice;

#[cfg(not(test))]
pub(crate) mod ir;
#[cfg(not(test))]
pub(crate) mod pointer;
#[cfg(not(test))]
pub(crate) mod translate;

type Handle = *mut c_void;

// SAFETY: Signatures from llvm-c/Core.h and llvm-c/BitReader.h. Each opaque
// reference is a pointer, LLVMBool is int, and LLVMValueRef arrays are dense.
unsafe extern "C" {
    fn LLVMContextCreate() -> Handle;
    fn LLVMContextDispose(context: Handle);
    fn LLVMCreateMemoryBufferWithMemoryRangeCopy(
        data: *const c_char,
        size: usize,
        name: *const c_char,
    ) -> Handle;
    fn LLVMDisposeMemoryBuffer(buffer: Handle);
    fn LLVMParseBitcodeInContext2(context: Handle, buffer: Handle, module: *mut Handle) -> c_int;
    fn LLVMDisposeModule(module: Handle);
    fn LLVMGetNamedMetadataNumOperands(module: Handle, name: *const c_char) -> u32;
    fn LLVMGetNamedMetadataOperands(module: Handle, name: *const c_char, dest: *mut Handle);
    fn LLVMIsAMDNode(value: Handle) -> Handle;
    fn LLVMGetMDNodeNumOperands(value: Handle) -> u32;
    fn LLVMGetMDNodeOperands(value: Handle, dest: *mut Handle);
    fn LLVMIsAMDString(value: Handle) -> Handle;
    fn LLVMGetMDString(value: Handle, length: *mut u32) -> *const u8;
    fn LLVMIsAConstantInt(value: Handle) -> Handle;
    fn LLVMConstIntGetSExtValue(value: Handle) -> i64;
    fn LLVMIsAConstantExpr(value: Handle) -> Handle;
    fn LLVMGetOperand(value: Handle, index: u32) -> Handle;
    fn LLVMIsAFunction(value: Handle) -> Handle;
    fn LLVMGetValueName2(value: Handle, length: *mut usize) -> *const u8;
}

// SAFETY: The LLVM-C type and integer accessors borrow opaque handles.
// The scripted metadata backend has only signed 64-bit values. The
// Apple capture checker uses real LLVM even in the standalone test crate.
#[cfg(any(not(test), feature = "comparison"))]
unsafe extern "C" {
    fn LLVMTypeOf(value: Handle) -> Handle;
    fn LLVMGetIntTypeWidth(ty: Handle) -> u32;
    fn LLVMGetTypeContext(ty: Handle) -> Handle;
    fn LLVMInt64TypeInContext(context: Handle) -> Handle;
    fn LLVMConstTrunc(value: Handle, dest: Handle) -> Handle;
    #[cfg(not(test))]
    fn LLVMConstIntGetZExtValue(value: Handle) -> u64;
}

pub(super) enum ParseError {
    Bitcode,
    Memory,
}

pub(super) struct Module {
    context: Handle,
    buffer: Handle,
    module: Handle,
}

impl Module {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, ParseError> {
        // SAFETY: The context has no inputs and the buffer copies this entire
        // initialized byte slice. Parse borrows both and writes one module.
        unsafe {
            let mut owner = Self {
                context: LLVMContextCreate(),
                buffer: LLVMCreateMemoryBufferWithMemoryRangeCopy(
                    bytes.as_ptr().cast(),
                    bytes.len(),
                    c"air".as_ptr(),
                ),
                module: null_mut(),
            };
            if owner.context.is_null() || owner.buffer.is_null() {
                return Err(ParseError::Memory);
            }
            if LLVMParseBitcodeInContext2(owner.context, owner.buffer, &mut owner.module) != 0
                || owner.module.is_null()
            {
                return Err(ParseError::Bitcode);
            }
            Ok(owner)
        }
    }

    pub(super) fn named<'m, 'a>(
        &'m self,
        name: &CStr,
        storage: &'a Storage,
    ) -> Result<&'a [Value<'m>], OutOfMemory> {
        // SAFETY: The module and NUL-terminated name are live and immutable.
        let count = unsafe { LLVMGetNamedMetadataNumOperands(self.module, name.as_ptr()) };
        if count == 0 {
            return Ok(&[]);
        }
        let Allocation(values) = storage.array::<Value>(count as usize)?;
        // SAFETY: The module has not changed since the count query. Value has
        // the layout of LLVMValueRef and every returned handle borrows self.
        unsafe {
            LLVMGetNamedMetadataOperands(self.module, name.as_ptr(), values.as_mut_ptr().cast());
        }
        Ok(values)
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        // SAFETY: Each non-null handle is uniquely owned, including on failed
        // parsing. Release the module before its backing buffer and context.
        unsafe {
            if !self.module.is_null() {
                LLVMDisposeModule(self.module);
            }
            if !self.buffer.is_null() {
                LLVMDisposeMemoryBuffer(self.buffer);
            }
            if !self.context.is_null() {
                LLVMContextDispose(self.context);
            }
        }
    }
}

// air_metadata.h bounds function and input records only. Lists of inputs
// and struct layouts can contain more than 64 operands.
pub(super) const MAX_OPS: usize = 64;

#[repr(transparent)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Value<'m>(Handle, PhantomData<&'m Module>);

impl<'m> Value<'m> {
    pub(super) fn present(self) -> bool {
        !self.0.is_null()
    }

    pub(super) fn is_node(self) -> bool {
        // SAFETY: Every non-null value comes from this still-borrowed module.
        self.present() && !unsafe { LLVMIsAMDNode(self.0) }.is_null()
    }

    pub(super) fn count(self) -> usize {
        if !self.is_node() {
            return 0;
        }
        // SAFETY: This is a live metadata node.
        unsafe { LLVMGetMDNodeNumOperands(self.0) as usize }
    }

    pub(super) fn operands(self, storage: &Storage) -> Result<&[Self], OutOfMemory> {
        let count = self.count();
        if count == 0 {
            return Ok(&[]);
        }
        let Allocation(values) = storage.array::<Self>(count)?;
        // SAFETY: This immutable node has exactly count operands. Each slot
        // has LLVMValueRef layout and receives a nullable module-owned value.
        unsafe { LLVMGetMDNodeOperands(self.0, values.as_mut_ptr().cast()) };
        Ok(values)
    }

    pub(super) fn record(self, values: &mut [Self; MAX_OPS]) -> &[Self] {
        let count = self.count();
        if count > MAX_OPS {
            // LLVM writes all operands. Preserve md_ops' bounded prefix and
            // its empty-record behavior if temporary allocation fails.
            let storage = Storage::default();
            let Ok(all) = self.operands(&storage) else {
                return &[];
            };
            values.copy_from_slice(&all[..MAX_OPS]);
            return values;
        }
        if count != 0 {
            // SAFETY: count is the operand count of a live node and fits in
            // the stack array, which has the representation of LLVMValueRef[].
            unsafe { LLVMGetMDNodeOperands(self.0, values.as_mut_ptr().cast()) };
        }
        &values[..count]
    }

    fn metadata_string(self) -> Option<(*const u8, u32)> {
        // SAFETY: The type inquiry accepts any live value. Only a verified
        // MDString reaches the data accessor.
        unsafe {
            if !self.present() || LLVMIsAMDString(self.0).is_null() {
                return None;
            }
            let mut len = 0;
            let data = LLVMGetMDString(self.0, &mut len);
            (!data.is_null()).then_some((data, len))
        }
    }

    pub(super) fn string(self) -> Option<&'m [u8]> {
        let (data, len) = self.metadata_string()?;
        // SAFETY: LLVM owns the MDString's declared byte range for the life
        // of the context. No method here can mutate a metadata string.
        let bytes = unsafe { slice::from_raw_parts(data, len as usize) };
        // C compares metadata as strings, including for embedded NULs.
        bytes.split(|&b| b == 0).next()
    }

    #[cfg(not(test))]
    pub(crate) fn variable_name(self) -> Option<&'m CStr> {
        let (data, _) = self.metadata_string()?;
        // SAFETY: LLVMGetMDString exposes MDString::getString().data().
        // LLVM's StringMapEntry appends a NUL to every key. Keep that
        // terminator in the borrow while Mesa copies the variable name.
        Some(unsafe { CStr::from_ptr(data.cast()) })
    }

    pub(super) fn int(self, default: i64) -> i64 {
        self.integer().unwrap_or(default)
    }

    fn integer_word(self) -> Option<Handle> {
        // SAFETY: The class inquiry accepts any live value.
        if !self.present() || unsafe { LLVMIsAConstantInt(self.0) }.is_null() {
            return None;
        }
        // SAFETY: Both LLVM accessors require a representable value.
        // Truncating a wide ConstantInt to i64 in the same context yields
        // another ConstantInt with the low word used by release builds.
        #[cfg(any(not(test), feature = "comparison"))]
        unsafe {
            let ty = LLVMTypeOf(self.0);
            if LLVMGetIntTypeWidth(ty) > 64 {
                return Some(LLVMConstTrunc(
                    self.0,
                    LLVMInt64TypeInContext(LLVMGetTypeContext(ty)),
                ));
            }
        }
        Some(self.0)
    }

    pub(crate) fn integer(self) -> Option<i64> {
        let word = self.integer_word()?;
        // SAFETY: This is a live integer constant of at most 64 bits.
        Some(unsafe { LLVMConstIntGetSExtValue(word) })
    }

    #[cfg(not(test))]
    pub(crate) fn constant_uint(self) -> Option<u64> {
        let word = self.integer_word()?;
        // SAFETY: This is a live integer constant of at most 64 bits.
        Some(unsafe { LLVMConstIntGetZExtValue(word) })
    }

    pub(super) fn function_name(self) -> Option<&'m [u8]> {
        let mut value = self.0;
        // SAFETY: Constant expressions have an operand zero. Each step
        // yields another module-owned value.
        unsafe {
            while !value.is_null() && !LLVMIsAConstantExpr(value).is_null() {
                value = LLVMGetOperand(value, 0);
            }
            if value.is_null() || LLVMIsAFunction(value).is_null() {
                return None;
            }
        }
        Self(value, PhantomData).name()
    }

    pub(crate) fn name(self) -> Option<&'m [u8]> {
        if !self.present() {
            return None;
        }
        // SAFETY: The live value's name is immutable here and LLVM reports
        // its exact size, excluding the terminator.
        unsafe {
            let mut len = 0;
            let data = LLVMGetValueName2(self.0, &mut len);
            if data.is_null() || len > isize::MAX as usize {
                return None;
            }
            Some(slice::from_raw_parts(data, len))
        }
    }
}
