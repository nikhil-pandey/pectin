//! Own one LLVM module from parsing through native shader emission. Mutating
//! passes and linking can invalidate LLVM values, so resolve the entry again
//! after each round of edits and borrow stage metadata only at the end.

mod link;

use super::ir::specialize::Constants;
use super::{Handle, Module, ParseError, Value};
use crate::air2nir;
use crate::stitch::constants::LIMIT;
use crate::storage::{self, Diagnostic, Storage};
use core::ffi::{CStr, c_char, c_int};
use core::marker::PhantomData;
use core::ptr::null_mut;
use core::slice;

// SAFETY: llvm-c/Core.h represents attributes, functions and modules by
// opaque pointers. LLVMAttributeFunctionIndex is unsigned -1.
unsafe extern "C" {
    fn LLVMGetNamedFunction(module: Handle, name: *const c_char) -> Handle;
    fn LLVMGetFirstFunction(module: Handle) -> Handle;
    fn LLVMGetFirstUse(value: Handle) -> Handle;
    fn LLVMGetSection(function: Handle) -> *const c_char;
    fn LLVMGetNextFunction(function: Handle) -> Handle;
    fn LLVMCountBasicBlocks(function: Handle) -> u32;
    fn LLVMGetEnumAttributeKindForName(name: *const c_char, len: usize) -> u32;
    fn LLVMCreateEnumAttribute(context: Handle, kind: u32, value: u64) -> Handle;
    fn LLVMRemoveStringAttributeAtIndex(
        function: Handle,
        index: u32,
        name: *const c_char,
        len: u32,
    );
    fn LLVMRemoveEnumAttributeAtIndex(function: Handle, index: u32, kind: u32);
    fn LLVMAddAttributeAtIndex(function: Handle, index: u32, attribute: Handle);
}

// SAFETY: The diagnostic adapter in air2nir.c lends the exclusive buffer
// only for the first error. The pass pipeline borrows the module synchronously.
unsafe extern "C" {
    fn pectin_air_error_buffer(ctx: Handle, size: &mut usize) -> *mut c_char;
    fn mf_air_run_cleanup_passes(module: Handle) -> c_int;
}

/// # Safety
/// Lend a live native context and its error buffer exclusively for the
/// returned borrow. An earlier failure must retain the first diagnostic.
pub(crate) unsafe fn error_buffer<'a>(ctx: Handle) -> Diagnostic<'a> {
    let mut size = 0;
    // SAFETY: The context lends its output once, or null on a repeat failure.
    let buffer = unsafe { pectin_air_error_buffer(ctx, &mut size) };
    // SAFETY: The output covers size bytes and is exclusive for this borrow.
    unsafe { storage::diagnostic(buffer, size) }
}

/// # Safety
/// Lend an exclusive translator context and its output through this call.
pub(super) unsafe fn report(ctx: Handle, message: &CStr) {
    // SAFETY: The buffer is used once and released before returning.
    unsafe { error_buffer(ctx) }.push(message.to_bytes());
}

#[repr(C)]
struct Linked {
    name: *const c_char,
    bitcode: *const u8,
    size: usize,
}

const _: () = {
    assert!(size_of::<Linked>() == 24 && align_of::<Linked>() == 8);
    assert!(core::mem::offset_of!(Linked, bitcode) == 8);
    assert!(core::mem::offset_of!(Linked, size) == 16);
};

pub(crate) struct Translation<'a> {
    ctx: Handle,
    device: Handle,
    name: &'a CStr,
    linked: &'a [Linked],
    constants: Option<&'a Constants>,
    declared: *mut [u64; LIMIT / 64],
    module: Module,
}

// A failure without a static message has already written a diagnostic.
pub(crate) type Result<T> = core::result::Result<T, Option<&'static CStr>>;

// Unused or already linked declarations need no further processing.
fn visible(node: Value<'_>) -> Option<(Handle, &[u8])> {
    let mut args = [Value::default(); super::MAX_OPS];
    let [tag, declaration, name, ..] = node.record(&mut args) else {
        return None;
    };
    let decl = declaration.0;
    if tag.string() != Some(b"air.visible_function_reference") || decl.is_null() {
        return None;
    }
    // SAFETY: The type check guards the function-only query. The result
    // borrows the module only until the next link operation.
    if unsafe {
        super::LLVMIsAFunction(decl).is_null()
            || LLVMCountBasicBlocks(decl) != 0
            || LLVMGetFirstUse(decl).is_null()
    } {
        return None;
    }
    Some((decl, name.string()?))
}

impl Translation<'_> {
    fn entry(&self) -> Result<Value<'_>> {
        // SAFETY: The module and NUL-terminated function name are live.
        let entry = unsafe { LLVMGetNamedFunction(self.module.module, self.name.as_ptr()) };
        if entry.is_null() {
            // SAFETY: The output belongs to this translation.
            let mut message = unsafe { error_buffer(self.ctx) };
            message.push(b"function ");
            message.push(self.name.to_bytes());
            message.push(b" not in module");
            return Err(None);
        }
        Ok(Value(entry, PhantomData))
    }

    pub(crate) fn link(&mut self) -> Result<()> {
        self.entry()?;
        let mut serial = 0u32;
        for depth in 0..=8 {
            // A link may replace operands of later records and append new
            // references. Re-read those records from the edited module, but
            // keep this round bounded by its original metadata count.
            let mut index = 0;
            let mut limit = usize::MAX;
            let mut progress = false;
            while index < limit {
                let storage = Storage::default();
                let nodes = self
                    .module
                    .named(c"air.visible_function_references", &storage)
                    .map_err(|_| Some(c"out of memory"))?;
                limit = limit.min(nodes.len());
                let mut next = None;
                while index < limit {
                    let node = nodes[index];
                    index += 1;
                    let Some((decl, target)) = visible(node) else {
                        continue;
                    };
                    if depth == 8 {
                        // SAFETY: The context buffer is disjoint from the
                        // module. The target name is read before any edit.
                        let mut message = unsafe { error_buffer(self.ctx) };
                        message.push(b"visible function ");
                        message.push(link::prefix(target, 80));
                        message.push(b": linked functions call each other more than 8 levels deep");
                        return Err(None);
                    }
                    if let Some(linked) = self.linked.iter().find(|lf| {
                        // SAFETY: Non-null descriptor names are C strings.
                        !lf.name.is_null()
                            && unsafe { CStr::from_ptr(lf.name) }.to_bytes() == target
                    }) {
                        next = Some((decl, linked));
                        break;
                    }
                    // Specialization may yet remove an unresolved call.
                }
                let Some((decl, linked)) = next else { break };
                // SAFETY: The linked descriptor is independent of the module.
                // Do not use any node or declaration handle after this edit.
                unsafe { link::import(self.ctx, &mut self.module, decl, linked, serial) }?;
                serial = serial.wrapping_add(1);
                progress = true;
            }
            if !progress {
                break;
            }
        }
        Ok(())
    }

    pub(crate) fn specialize(&mut self) -> Result<()> {
        // SAFETY: Only this operation accesses the native context's initialized
        // declaration bitset. End the borrow before any further native calls.
        let declared = unsafe { &mut *self.declared };
        self.module
            .specialize(self.constants, declared, || {
                // SAFETY: The live context's error buffer is disjoint from the
                // declaration bitset and all of the module's LLVM storage.
                unsafe { error_buffer(self.ctx) }
            })
            .then_some(())
            .ok_or(None)
    }

    pub(crate) fn inline_helpers(&mut self) -> Result<()> {
        let entry = self.entry()?.0;
        const FUNCTION: u32 = u32::MAX;
        // SAFETY: Attribute edits preserve the module's function list and
        // the entry. All functions and attributes use the same context.
        unsafe {
            let ai = LLVMGetEnumAttributeKindForName(c"alwaysinline".as_ptr(), 12);
            let ni = LLVMGetEnumAttributeKindForName(c"noinline".as_ptr(), 8);
            let always = LLVMCreateEnumAttribute(self.module.context, ai, 0);
            let mut f = LLVMGetFirstFunction(self.module.module);
            while !f.is_null() {
                // Metal's stitcher sets no-builtins on the kernel alone.
                // LLVM refuses to inline across that mismatch.
                LLVMRemoveStringAttributeAtIndex(f, FUNCTION, c"no-builtins".as_ptr(), 11);
                if f != entry && LLVMCountBasicBlocks(f) != 0 {
                    LLVMRemoveEnumAttributeAtIndex(f, FUNCTION, ni);
                    LLVMAddAttributeAtIndex(f, FUNCTION, always);
                }
                f = LLVMGetNextFunction(f);
            }
        }
        Ok(())
    }

    pub(crate) fn cleanup(&mut self) -> Result<()> {
        // SAFETY: The pass pipeline has exclusive access. Only after it
        // returns do we inspect the surviving constructors and declarations.
        if unsafe { mf_air_run_cleanup_passes(self.module.module) } == 0 {
            return Err(Some(c"LLVM passes failed"));
        }
        if !self.module.static_init_evaluated() {
            return Err(Some(
                c"function-constant initialiser (air.static_init) not evaluated",
            ));
        }
        self.check_calls()
    }

    // A declaration that survives cleanup requires an indirect call, which
    // V3D cannot perform. Diagnose a missing pipeline function by name first.
    fn check_calls(&self) -> Result<()> {
        let storage = Storage::default();
        let nodes = self
            .module
            .named(c"air.visible_function_references", &storage)
            .map_err(|_| Some(c"out of memory"))?;
        if let Some((_, target)) = nodes.iter().copied().find_map(visible) {
            return self.unresolved(target, true);
        }
        // SAFETY: No edits occur during the walk. Function names and the
        // nullable C section string borrow the immutable destination module.
        unsafe {
            let mut f = LLVMGetFirstFunction(self.module.module);
            while !f.is_null() {
                if LLVMCountBasicBlocks(f) == 0 && !LLVMGetFirstUse(f).is_null() {
                    let section = LLVMGetSection(f);
                    let name = Value(f, PhantomData).name().unwrap_or_default();
                    let name = name.split(|&byte| byte == 0).next().unwrap_or_default();
                    const MARKER: &[u8] = b".MTL_VISIBLE_FN_REF";
                    if (!section.is_null() && CStr::from_ptr(section) == c"air.externally_defined")
                        || name.windows(MARKER.len()).any(|word| word == MARKER)
                    {
                        return self.unresolved(name, false);
                    }
                }
                f = LLVMGetNextFunction(f);
            }
        }
        Ok(())
    }

    fn unresolved(&self, name: &[u8], visible: bool) -> Result<()> {
        // SAFETY: The caller's buffer is disjoint from the immutable name.
        let mut message = unsafe { error_buffer(self.ctx) };
        if visible {
            message.push(b"calls visible function ");
            message.push(link::prefix(name, 80));
            message.push(b", which the pipeline does not link (MTLLinkedFunctions)");
        } else {
            message.push(b"calls externally defined function ");
            message.push(link::prefix(name, 100));
            message.push(b", which is not a linked visible function");
        }
        Err(None)
    }

    fn emit(&mut self) -> Result<Handle> {
        let entry = self.entry()?;
        let (stage, inputs, outputs) = air2nir::stage(&self.module, entry)?;
        // SAFETY: The stage and both metadata operands belong to this
        // entry. The adapter consumes them before the module is dropped.
        Ok(unsafe {
            super::ir::entry::emit(
                self.ctx,
                self.device,
                self.name.as_ptr(),
                entry,
                stage,
                inputs,
                outputs,
            )
        })
    }
}

/// # Safety
/// ctx is an exclusive, initialized translator context. Supply readable
/// bitcode, a C name and count live linked descriptors per air2nir.h.
/// The device and optional constants obey mf_air_to_nir_linked's contract.
/// Supply the disjoint, initialized declaration bitset in ctx's output info.
/// No other code may access it during specialization.
// SAFETY: Sole definition of mf_air_translate in air2nir.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_translate(
    ctx: Handle,
    device: Handle,
    bitcode: *const u8,
    size: usize,
    name: *const c_char,
    constants: Option<&Constants>,
    declared: *mut [u64; LIMIT / 64],
    linked: *const Linked,
    count: u32,
) -> Handle {
    // SAFETY: Empty inputs may use null. Nonempty ranges and name are
    // supplied by the caller and borrowed only during translation.
    let (bytes, name, linked) = unsafe {
        let bytes = if size == 0 {
            &[]
        } else {
            slice::from_raw_parts(bitcode, size)
        };
        let linked = if count == 0 {
            &[]
        } else {
            slice::from_raw_parts(linked, count as usize)
        };
        (bytes, CStr::from_ptr(name), linked)
    };
    let result = Module::parse(bytes)
        .map_err(|err| {
            Some(match err {
                ParseError::Memory => c"out of memory",
                ParseError::Bitcode => c"bitcode does not parse",
            })
        })
        .and_then(|module| {
            let mut job = Translation {
                ctx,
                device,
                name,
                constants,
                declared,
                linked,
                module,
            };
            air2nir::prepare(&mut job)?;
            job.emit()
        });
    match result {
        Ok(shader) => shader,
        Err(message) => {
            if let Some(message) = message {
                // SAFETY: This writes a static diagnostic to the caller's buffer.
                unsafe { report(ctx, message) };
            }
            null_mut()
        }
    }
}
