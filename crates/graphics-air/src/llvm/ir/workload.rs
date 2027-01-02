//! Compare the original analysis, lowering and reflection of every assembled AIR module.
use super::{
    Handle, Instruction, LLVMGetFirstBasicBlock, LLVMGetFirstInstruction, LLVMGetNextBasicBlock,
    LLVMGetNextInstruction, Value, opcode,
};
use crate::llvm::{LLVMContextCreate, Module};
use crate::{nir, reflect};
use core::ffi::{CStr, c_char, c_int};
use core::marker::PhantomData;
use core::ptr::null_mut;
use core::slice;
use std::ffi::CString;

mod analysis;

// SAFETY: These LLVM C operations borrow opaque module, value and buffer
// handles. LLVM owns the file error string until LLVMDisposeMessage.
unsafe extern "C" {
    fn LLVMCreateMemoryBufferWithContentsOfFile(
        path: *const c_char,
        buffer: &mut Handle,
        error: &mut *mut c_char,
    ) -> c_int;
    fn LLVMDisposeMessage(message: *mut c_char);
    fn LLVMGetBufferStart(buffer: Handle) -> *const u8;
    fn LLVMGetBufferSize(buffer: Handle) -> usize;
    fn LLVMGetFirstGlobal(module: Handle) -> Handle;
    fn LLVMGetNextGlobal(global: Handle) -> Handle;
    fn LLVMGetFirstFunction(module: Handle) -> Handle;
    fn LLVMGetNextFunction(function: Handle) -> Handle;
    fn LLVMIsDeclaration(value: Handle) -> c_int;
    fn LLVMCountParams(function: Handle) -> u32;
    fn LLVMGetParam(function: Handle, index: u32) -> Handle;
}

// The remaining native comparisons in tests/graphics/reflect/fixtures.c
// borrow the given module synchronously. Only specialization edits clones.
unsafe extern "C" {
    fn pectin_test_specialization(module: Handle);
    fn pectin_test_order(function: Value<'_>);
    fn pectin_test_uniformity(block: Handle);
    fn pectin_test_pointer(function: Value<'_>, value: Value<'_>);
    fn pectin_test_call(inst: Value<'_>, arithmetic: bool);
    fn pectin_test_totals(counts: &mut [u32; 8]);
}

impl Module {
    fn fixture(path: &CStr) -> Option<Self> {
        let mut buffer = null_mut();
        let mut error = null_mut();
        // SAFETY: The path is terminated. Both outputs are disjoint and writable.
        if unsafe {
            LLVMCreateMemoryBufferWithContentsOfFile(path.as_ptr(), &mut buffer, &mut error)
        } != 0
        {
            // SAFETY: LLVM supplies a terminated message on failure, owned by this call.
            unsafe {
                std::eprintln!(
                    "{}: {}",
                    path.to_string_lossy(),
                    CStr::from_ptr(error).to_string_lossy()
                );
                LLVMDisposeMessage(error);
            }
            return None;
        }
        let mut owner = Self {
            // SAFETY: The new context and file buffer are owned by this module.
            context: unsafe { LLVMContextCreate() },
            buffer,
            module: null_mut(),
        };
        assert!(owner.parse_bitcode(), "invalid bitcode in {path:?}");
        Some(owner)
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: LLVM retains the file buffer until this owner drops. The
        // parsed module is nonempty and never mutates its backing bytes.
        unsafe {
            let len = LLVMGetBufferSize(self.buffer);
            assert!(len != 0 && len <= isize::MAX as usize);
            slice::from_raw_parts(LLVMGetBufferStart(self.buffer), len)
        }
    }
}

#[derive(Clone, Copy)]
struct Function<'m>(Value<'m>);

impl<'m> Function<'m> {
    fn params(self) -> impl Iterator<Item = Value<'m>> {
        // SAFETY: The function comes from LLVM's definition list.
        let count = unsafe { LLVMCountParams(self.0.0) };
        (0..count).map(move |i| {
            // SAFETY: i is in the function's fixed parameter list.
            Value(unsafe { LLVMGetParam(self.0.0, i) }, PhantomData)
        })
    }

    fn compare_value(self, value: Value<'m>) {
        analysis::compare_value(value);
        if analysis::is_pointer(value) {
            // SAFETY: The walk borrows a verified pointer in this function.
            unsafe { pectin_test_pointer(self.0, value) };
            analysis::compare_opaque(value);
        }
    }

    fn compare(self, arithmetic: bool) -> usize {
        // SAFETY: The fixture borrows the function and visits only its blocks.
        unsafe { pectin_test_order(self.0) };
        analysis::compare_function(self.0);
        for arg in self.params() {
            self.compare_value(arg);
        }
        let mut count = 0;
        // SAFETY: Each cursor is a member of this function. The visitors
        // build separate NIR shaders and never modify the borrowed LLVM IR.
        unsafe {
            let mut block = LLVMGetFirstBasicBlock(self.0.0);
            while !block.is_null() {
                pectin_test_uniformity(block);
                let mut raw = LLVMGetFirstInstruction(block);
                while !raw.is_null() {
                    let value = Value(raw, PhantomData);
                    let inst = Instruction { value };
                    self.compare_value(value);
                    if inst.opcode() == opcode::CALL {
                        pectin_test_call(value, arithmetic);
                    }
                    for operand in inst.operands() {
                        analysis::compare_shape(operand);
                    }
                    count += 1;
                    raw = LLVMGetNextInstruction(raw);
                }
                block = LLVMGetNextBasicBlock(block);
            }
        }
        count
    }
}

#[derive(Default)]
struct Counts {
    lookups: usize,
    instructions: usize,
    globals: usize,
}

impl Counts {
    fn compare(&mut self, module: &Module) {
        let bytes = module.bytes();
        // SAFETY: The specialization probes work on independent module clones.
        unsafe { pectin_test_specialization(module.module) };
        reflect::compare(bytes, None, 128);
        reflect::compare(bytes, Some(c"missing"), 128);
        self.lookups += 2;
        // SAFETY: The module remains immutable. The LLVM iterators yield
        // globals and functions owned by this module throughout each check.
        unsafe {
            let mut global = LLVMGetFirstGlobal(module.module);
            while !global.is_null() {
                analysis::compare_global(Value(global, PhantomData));
                self.globals += 1;
                global = LLVMGetNextGlobal(global);
            }
            let mut function = LLVMGetFirstFunction(module.module);
            while !function.is_null() {
                if LLVMIsDeclaration(function) == 0 {
                    let f = Function(Value(function, PhantomData));
                    // The original name comparison and lookup stop at the first NUL.
                    let bytestring = f.0.name().unwrap_or_default();
                    let name = bytestring.split(|&c| c == 0).next().unwrap_or_default();
                    self.instructions += f.compare(name == b"arithmetic_cases");
                    let name = CString::new(name).unwrap();
                    reflect::compare(bytes, Some(&name), 128);
                    self.lookups += 1;
                }
                function = LLVMGetNextFunction(function);
            }
        }
    }

    fn report(self, modules: usize) {
        let mut totals = [0; 8];
        // SAFETY: The fixture writes exactly eight uint32_t counters.
        unsafe { pectin_test_totals(&mut totals) };
        let [
            constants,
            simd,
            imageblock,
            calls,
            textures,
            pointers,
            orders,
            uniformity,
        ] = totals;
        std::println!("PASS AIR function constant specialization matched for {constants} cases");
        std::println!("PASS AIR SIMD lowering matched for {simd} calls");
        std::println!("PASS AIR imageblock lowering matched for {imageblock} calls");
        std::println!("PASS AIR arithmetic dispatch matched for {calls} calls");
        std::println!("PASS AIR texture lowering matched for {textures} calls");
        std::println!(
            "PASS AIR reflection matched for {} lookups in {modules} modules",
            self.lookups
        );
        std::println!(
            "PASS AIR analysis matched for {} instructions and {} globals",
            self.instructions,
            self.globals
        );
        std::println!("PASS AIR pointer analysis matched for {pointers} walks");
        std::println!(
            "PASS AIR control flow matched for {orders} block orders and {uniformity} uniformity checks"
        );
    }
}

/// # Safety
/// The host supplies argc live, terminated arguments through main's return.
// SAFETY: This archive supplies the sole entry point for reflect_parity.
#[unsafe(export_name = "main")]
unsafe extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    assert!(argc > 1);
    // SAFETY: The argument count includes the executable name.
    let paths = unsafe { &slice::from_raw_parts(argv, argc as usize)[1..] };
    nir::with_glsl(|| {
        let mut counts = Counts::default();
        for &path in paths {
            // SAFETY: Each path is a terminated startup argument.
            let Some(module) = Module::fixture(unsafe { CStr::from_ptr(path) }) else {
                return 1;
            };
            counts.compare(&module);
        }
        counts.report(paths.len());
        0
    })
}
