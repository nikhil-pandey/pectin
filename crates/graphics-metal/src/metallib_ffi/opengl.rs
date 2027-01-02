//! AppleMetalOpenGLRenderer submits packed AIR or fixed-function state.
//! Resolve the matched GLD and LLVM pair in the application process, as in
//! graphics/metal/opengl.h at 8c58c720. Never use the host compiler's LLVM.
use crate::objc::Object;
use core::cell::UnsafeCell;
use core::ffi::{c_char, c_void};
use core::mem::{offset_of, transmute};
use core::ptr::null_mut;

type Handle = *mut c_void;
type Selector = *const c_void;
type Initialize = unsafe extern "C" fn();
type Generate = unsafe extern "C" fn(Handle, *const c_void, usize) -> Handle;
type GenerateWithState =
    unsafe extern "C" fn(Handle, *const c_void, usize, *const c_void, usize) -> Handle;
type Create = unsafe extern "C" fn() -> Handle;
type Dispose = unsafe extern "C" fn(Handle);
type WriteBitcode = unsafe extern "C" fn(Handle) -> Handle;
type BufferStart = unsafe extern "C" fn(Handle) -> *const c_char;
type BufferSize = unsafe extern "C" fn(Handle) -> usize;

struct Compiler {
    generate: Generate,
    generate_with_state: GenerateWithState,
    context_create: Create,
    context_dispose: Dispose,
    write_bitcode: WriteBitcode,
    module_dispose: Dispose,
    buffer_start: BufferStart,
    buffer_size: BufferSize,
    buffer_dispose: Dispose,
}

// Darwin dlfcn.h, os/lock.h and objc/message.h. The SDK declares objc_msgSend
// without arguments and requires a cast to the method's calling convention.
unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: i32) -> Handle;
    fn dlsym(library: Handle, symbol: *const c_char) -> *mut c_void;
    fn os_unfair_lock_lock(lock: *mut u32);
    fn os_unfair_lock_unlock(lock: *mut u32);
    fn objc_getClass(name: *const c_char) -> Object;
    fn objc_msgSend();
}

impl Compiler {
    /// # Safety
    /// Call once under the process-wide GLD lock. Both 32023 libraries
    /// and their initialize routine must remain loaded for process life.
    unsafe fn load() -> Option<Self> {
        const LAZY_LOCAL: i32 = 0x1 | 0x4;
        let plugin_path = c"/System/Library/Extensions/AppleMetalOpenGLRenderer.bundle/Contents/PlugIns/libGLDPlugin32023.dylib";
        let llvm_path = c"/System/Library/PrivateFrameworks/GPUCompiler.framework/Versions/32023/Libraries/libLLVM.dylib";
        // SAFETY: Both names are terminated. Preserve both opens and the
        // original process-lifetime handles, including on partial failure.
        let (plugin, llvm) = unsafe {
            (
                dlopen(plugin_path.as_ptr(), LAZY_LOCAL),
                dlopen(llvm_path.as_ptr(), LAZY_LOCAL),
            )
        };
        macro_rules! symbol {
            ($library:ident, $name:literal, $signature:ty) => {{
                if $library.is_null() {
                    return None;
                }
                // SAFETY: The handle remains open and the name is terminated.
                let address = unsafe { dlsym($library, $name.as_ptr()) };
                if address.is_null() {
                    return None;
                }
                // SAFETY: Each entry uses the corresponding GLD or LLVM C
                // signature in the original plug-in's 32023 symbol table.
                unsafe { transmute::<*mut c_void, $signature>(address) }
            }};
        }
        let initialize = symbol!(plugin, c"oglCodeGenServiceInitialize", Initialize);
        let compiler = Self {
            generate: symbol!(plugin, c"oglCodeGenServiceGenerateIR", Generate),
            generate_with_state: symbol!(
                plugin,
                c"oglCodeGenServiceGenerateIRWithPluginData",
                GenerateWithState
            ),
            context_create: symbol!(llvm, c"LLVMContextCreate", Create),
            context_dispose: symbol!(llvm, c"LLVMContextDispose", Dispose),
            write_bitcode: symbol!(llvm, c"LLVMWriteBitcodeToMemoryBuffer", WriteBitcode),
            module_dispose: symbol!(llvm, c"LLVMDisposeModule", Dispose),
            buffer_start: symbol!(llvm, c"LLVMGetBufferStart", BufferStart),
            buffer_size: symbol!(llvm, c"LLVMGetBufferSize", BufferSize),
            buffer_dispose: symbol!(llvm, c"LLVMDisposeMemoryBuffer", Dispose),
        };
        // SAFETY: Every required entry resolved and the caller serializes initialization.
        unsafe { initialize() };
        Some(compiler)
    }
}

struct State {
    attempted: bool,
    compiler: Option<Compiler>,
}

struct Loader {
    lock: UnsafeCell<u32>,
    state: UnsafeCell<State>,
}

// SAFETY: Only the lock owner may initialize the state. Published function
// pointers are immutable and both libraries remain loaded.
unsafe impl Sync for Loader {}

fn compiler() -> Option<&'static Compiler> {
    static GLD: Loader = Loader {
        lock: UnsafeCell::new(0),
        state: UnsafeCell::new(State {
            attempted: false,
            compiler: None,
        }),
    };
    // SAFETY: The stationary, zero-initialized unfair lock has the SDK's
    // 32-bit layout. The first lookup is final, even when a library or
    // symbol was missing. No write can follow publication.
    unsafe {
        os_unfair_lock_lock(GLD.lock.get());
        let state = GLD.state.get();
        if !(*state).attempted {
            (*state).compiler = Compiler::load();
            (*state).attempted = true;
        }
        let compiler = (*state).compiler.as_ref();
        os_unfair_lock_unlock(GLD.lock.get());
        compiler
    }
}

#[repr(C)]
struct Selectors {
    responds: Selector,
    bitcode: Selector,
    kind: Selector,
    plugin: Selector,
    bytes: Selector,
    length: Selector,
    data: Selector,
}

const _: () = {
    assert!(size_of::<Selectors>() == 56 && align_of::<Selectors>() == 8);
    assert!(offset_of!(Selectors, responds) == 0 && offset_of!(Selectors, bitcode) == 8);
    assert!(offset_of!(Selectors, kind) == 16 && offset_of!(Selectors, plugin) == 24);
    assert!(offset_of!(Selectors, bytes) == 32 && offset_of!(Selectors, length) == 40);
    assert!(offset_of!(Selectors, data) == 48);
};

/// # Safety
/// Supply a live function or nil and the seven registered selectors from
/// reflection.h. The returned data object is borrowed. The method receivers
/// and data must remain live and stable for these synchronous, nonthrowing
/// calls on the application's thread.
// SAFETY: native/metallib.h checks the selector layout on both slices.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_function_air(function: Object, selectors: &Selectors) -> Object {
    // -[MTLFunction bitcodeType] of newFunctionWithGLCoreIR:inputsDescription:functionType:
    const OPENGL: u8 = 1;
    type Message = unsafe extern "C" fn();
    type Responds = unsafe extern "C" fn(Object, Selector, Selector) -> i8;
    type Pointer = unsafe extern "C" fn(Object, Selector) -> Object;
    type Length = unsafe extern "C" fn(Object, Selector) -> usize;
    type Kind = unsafe extern "C" fn(Object, Selector) -> u8;
    type Data = unsafe extern "C" fn(Object, Selector, *const c_char, usize) -> Object;

    // SAFETY: These method signatures match the original arm64 and x86_64
    // Objective-C calls. The device declares BOOL as signed char, bitcodeType
    // as unsigned char, and NSUInteger as a machine word. None returns a struct.
    let (responds, pointer, length, kind, data) = unsafe {
        (
            transmute::<Message, Responds>(objc_msgSend),
            transmute::<Message, Pointer>(objc_msgSend),
            transmute::<Message, Length>(objc_msgSend),
            transmute::<Message, Kind>(objc_msgSend),
            transmute::<Message, Data>(objc_msgSend),
        )
    };
    let optional = |selector| {
        // SAFETY: Only bitcodeData and pluginData use this zero-argument
        // object getter, and only on a receiver that implements it.
        unsafe {
            if responds(function, selectors.responds, selector) != 0 {
                pointer(function, selector)
            } else {
                null_mut()
            }
        }
    };
    let code = optional(selectors.bitcode);
    // SAFETY: The code is nil or NSData. Only query the kind for nonempty
    // code, and only if the function implements the selector.
    unsafe {
        if length(code, selectors.length) == 0
            || responds(function, selectors.responds, selectors.kind) == 0
            || kind(function, selectors.kind) != OPENGL
        {
            return code;
        }
    }

    let Some(compiler) = compiler() else {
        return null_mut();
    };
    let state = optional(selectors.plugin);
    // SAFETY: The live data objects own their byte ranges throughout
    // generation. The module, bitcode buffer and context all belong to
    // the same loaded LLVM. Copy before disposal in reverse ownership order.
    unsafe {
        let context = (compiler.context_create)();
        let module = if length(state, selectors.length) != 0 {
            (compiler.generate_with_state)(
                context,
                pointer(code, selectors.bytes),
                length(code, selectors.length),
                pointer(state, selectors.bytes),
                length(state, selectors.length),
            )
        } else {
            (compiler.generate)(
                context,
                pointer(code, selectors.bytes),
                length(code, selectors.length),
            )
        };
        let mut air = null_mut();
        if !module.is_null() {
            let buffer = (compiler.write_bitcode)(module);
            if !buffer.is_null() {
                air = data(
                    objc_getClass(c"NSData".as_ptr()),
                    selectors.data,
                    (compiler.buffer_start)(buffer),
                    (compiler.buffer_size)(buffer),
                );
                (compiler.buffer_dispose)(buffer);
            }
            (compiler.module_dispose)(module);
        }
        (compiler.context_dispose)(context);
        air
    }
}
