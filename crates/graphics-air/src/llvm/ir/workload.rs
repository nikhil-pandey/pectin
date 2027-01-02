//! Compare the original analysis, lowering and reflection of every assembled AIR module.
use super::{Handle, Instruction, Value, opcode};
use crate::llvm::{LLVMContextCreate, Module};
use crate::{nir, reflect};
use core::ffi::{CStr, c_char, c_int};
use core::marker::PhantomData;
use core::ptr::null_mut;
use core::slice;
use std::ffi::CString;

mod analysis;
pub(crate) use analysis::{fixture_shape, wide_shape};
mod flow;
mod pointer;

// SAFETY: These LLVM C operations borrow opaque module, value and buffer
// handles. LLVM owns the file error string until LLVMDisposeMessage.
unsafe extern "C" {
    fn LLVMCreateMemoryBufferWithContentsOfFile(
        path: *const c_char,
        buffer: &mut Handle,
        error: &mut *mut c_char,
    ) -> c_int;
    fn LLVMPrintValueToString(value: Handle) -> *mut c_char;
    fn LLVMDisposeMessage(message: *mut c_char);
    fn LLVMGetBufferStart(buffer: Handle) -> *const u8;
    fn LLVMGetBufferSize(buffer: Handle) -> usize;
    fn LLVMGetFirstGlobal(module: Handle) -> Handle;
    fn LLVMGetNextGlobal(global: Handle) -> Handle;
    fn LLVMGetFirstFunction(module: Handle) -> Handle;
    fn LLVMGetNextFunction(function: Handle) -> Handle;
    fn LLVMIsDeclaration(value: Handle) -> c_int;
    fn LLVMCountIncoming(phi: Handle) -> u32;
    fn LLVMGetIncomingValue(phi: Handle, index: u32) -> Handle;
    fn LLVMCountParams(function: Handle) -> u32;
    fn LLVMGetParam(function: Handle, index: u32) -> Handle;
}

// The remaining native comparisons in tests/graphics/reflect/fixtures.c
// borrow the given calls synchronously.
unsafe extern "C" {
    fn compare_texture(inst: Value<'_>) -> u32;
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

impl Value<'_> {
    pub(crate) fn identity(self) -> usize {
        self.0.addr()
    }
}

impl<'m> Instruction<'m> {
    pub(crate) fn first_operand_is_callee(self) -> bool {
        assert_eq!(self.opcode(), opcode::CALL);
        // SAFETY: The LLVM call and all its operands are live in this module.
        self.operands().next().unwrap().0 == unsafe { super::LLVMGetCalledValue(self.value().0) }
    }

    pub(crate) fn text(self) -> std::string::String {
        // SAFETY: LLVM returns an owned terminated message. Copy it before release.
        unsafe {
            let message = LLVMPrintValueToString(self.value().0);
            let text = CStr::from_ptr(message).to_string_lossy().into_owned();
            LLVMDisposeMessage(message);
            text
        }
    }

    fn incoming(self) -> impl Iterator<Item = Value<'m>> {
        assert_eq!(self.opcode(), opcode::PHI);
        // SAFETY: Only immutable phi instructions pass the check.
        let count = unsafe { LLVMCountIncoming(self.value().0) };
        (0..count).map(move |i| {
            // SAFETY: The index is within the phi's incoming value list.
            Value(
                unsafe { LLVMGetIncomingValue(self.value().0, i) },
                PhantomData,
            )
        })
    }
}

#[derive(Clone, Copy)]
struct Function<'m> {
    value: Value<'m>,
}

impl<'m> Function<'m> {
    fn params(self) -> impl Iterator<Item = Value<'m>> {
        // SAFETY: The function comes from LLVM's definition list.
        let count = unsafe { LLVMCountParams(self.value.0) };
        (0..count).map(move |i| {
            // SAFETY: i is in the function's fixed parameter list.
            Value(unsafe { LLVMGetParam(self.value.0, i) }, PhantomData)
        })
    }

    fn compare_value(self, value: Value<'m>, counts: &mut Counts) {
        analysis::compare_value(value);
        if analysis::is_pointer(value) {
            counts.pointers += pointer::compare(self, value);
            analysis::compare_opaque(value);
        }
    }

    fn compare(self, arithmetic: bool, counts: &mut Counts) {
        flow::compare(self, counts);
        analysis::compare_function(self.value);
        for arg in self.params() {
            self.compare_value(arg, counts);
        }
        for inst in self.value.instructions() {
            self.compare_value(inst.value(), counts);
            if inst.opcode() == opcode::CALL {
                // SAFETY: These probes inspect a verified call and borrow its module.
                counts.textures += unsafe { compare_texture(inst.value()) } as usize;
                counts.simd += nir::reflection::compare_simd(inst);
                counts.imageblock += nir::reflection::compare_imageblock(inst);
                if arithmetic {
                    counts.calls += nir::reflection::compare_arithmetic(inst);
                }
            }
            for operand in inst.operands() {
                analysis::compare_shape(operand);
            }
            counts.instructions += 1;
        }
    }
}

#[derive(Default)]
struct Counts {
    lookups: usize,
    instructions: usize,
    globals: usize,
    constants: usize,
    imageblock: usize,
    simd: usize,
    textures: usize,
    calls: usize,
    pointers: usize,
    orders: usize,
    uniformity: usize,
}

impl Counts {
    fn compare(&mut self, module: &Module) {
        let bytes = module.bytes();
        self.constants += super::specialize::workload::compare(module);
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
                    let f = Function {
                        value: Value(function, PhantomData),
                    };
                    // The original name comparison and lookup stop at the first NUL.
                    let bytestring = f.value.name().unwrap_or_default();
                    let name = bytestring.split(|&c| c == 0).next().unwrap_or_default();
                    f.compare(name == b"arithmetic_cases", self);
                    let name = CString::new(name).unwrap();
                    reflect::compare(bytes, Some(&name), 128);
                    self.lookups += 1;
                }
                function = LLVMGetNextFunction(function);
            }
        }
    }

    fn report(self, modules: usize) {
        std::println!(
            "PASS AIR function constant specialization matched for {} cases",
            self.constants
        );
        std::println!("PASS AIR SIMD lowering matched for {} calls", self.simd);
        std::println!(
            "PASS AIR imageblock lowering matched for {} calls",
            self.imageblock
        );
        std::println!(
            "PASS AIR arithmetic dispatch matched for {} calls",
            self.calls
        );
        std::println!(
            "PASS AIR texture lowering matched for {} calls",
            self.textures
        );
        std::println!(
            "PASS AIR reflection matched for {} lookups in {modules} modules",
            self.lookups
        );
        std::println!(
            "PASS AIR analysis matched for {} instructions and {} globals",
            self.instructions,
            self.globals
        );
        std::println!(
            "PASS AIR pointer analysis matched for {} walks",
            self.pointers
        );
        std::println!(
            "PASS AIR control flow matched for {} block orders and {} uniformity checks",
            self.orders,
            self.uniformity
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
