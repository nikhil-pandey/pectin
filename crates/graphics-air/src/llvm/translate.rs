//! Own one LLVM module from parsing through native shader emission. Mutating
//! passes and linking can invalidate LLVM values, so resolve the entry again
//! after each round of edits and borrow stage metadata only at the end.

mod link;

use super::ir::specialize::Constants;
use super::{Handle, Module, ParseError, Value};
use crate::air2nir::{self, interface::Varyings};
use crate::nir::interface::Info;
use crate::stitch::constants::LIMIT;
use crate::storage::{self, Diagnostic, Storage};
use core::cell::Cell;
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

// SAFETY: The pass pipeline borrows the module synchronously.
unsafe extern "C" {
    fn mf_air_run_cleanup_passes(module: Handle) -> c_int;
}

// The first failure takes the caller's writer. All later diagnostics go
// into an empty writer, including when the first one had zero capacity.
type ErrorBuffer<'a> = Cell<Option<Diagnostic<'a>>>;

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
    error: &'a ErrorBuffer<'a>,
    device: Handle,
    name: &'a CStr,
    linked: &'a [Linked],
    constants: Option<&'a Constants>,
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
            let mut message = self.error.take().unwrap_or_default();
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
                        let mut message = self.error.take().unwrap_or_default();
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
                unsafe { link::import(self.error, &mut self.module, decl, linked, serial) }?;
                serial = serial.wrapping_add(1);
                progress = true;
            }
            if !progress {
                break;
            }
        }
        Ok(())
    }

    pub(crate) fn specialize(&mut self, declared: &mut [u64; LIMIT / 64]) -> Result<()> {
        self.module
            .specialize(self.constants, declared, || {
                self.error.take().unwrap_or_default()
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
        let mut message = self.error.take().unwrap_or_default();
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

    fn emit(&self, info: &mut Info, vary: Option<&mut Varyings>, opencl: bool) -> Result<Handle> {
        let function = self.entry()?;
        let (stage, inputs, outputs) = air2nir::stage(&self.module, function)?;
        let entry = super::ir::entry::Entry {
            function,
            stage,
            inputs,
            outputs,
            opencl,
        };
        // SAFETY: The device and optional varying table belong to this
        // translation. The shader and module outlive all emission operations.
        Ok(unsafe {
            entry.emit(
                self.device,
                self.name,
                info,
                vary,
                self.error.take().unwrap_or_default(),
            )
        })
    }
}

/// # Safety
/// Supply a live device or null for offline compilation, readable bitcode,
/// a terminated name and optional immutable function constants. The optional
/// varying table, info record and diagnostic buffer must be disjoint and
/// exclusively lent to the translator until it returns.
// SAFETY: Sole implementation of the single-module entry in air2nir.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_to_nir(
    device: Handle,
    bitcode: *const u8,
    size: usize,
    name: *const c_char,
    constants: Option<&Constants>,
    vary: Option<&mut Varyings>,
    info: *mut Info,
    error: *mut c_char,
    capacity: usize,
) -> Handle {
    // SAFETY: A zero count permits the null descriptor array.
    unsafe {
        translate(
            Input {
                device,
                bitcode,
                size,
                name,
                constants,
                linked: core::ptr::null(),
                count: 0,
                opencl: false,
            },
            vary,
            info,
            error,
            capacity,
        )
    }
}

/// One unpublished compute or render stage lent by the native pipeline.
/// Varyings belong to the pipeline and survive both render translations.
#[repr(C)]
pub struct Stage {
    device: Handle,
    bitcode: *const u8,
    size: usize,
    name: *const c_char,
    constants: *const Constants,
    linked: *const Linked,
    count: u32,
    opencl: bool,
    info: *mut Info,
    shader: *mut Handle,
    error: *mut c_char,
    capacity: usize,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Stage>() == 88 && align_of::<Stage>() == 8);
    assert!(offset_of!(Stage, device) == 0 && offset_of!(Stage, bitcode) == 8);
    assert!(offset_of!(Stage, size) == 16 && offset_of!(Stage, name) == 24);
    assert!(offset_of!(Stage, constants) == 32 && offset_of!(Stage, linked) == 40);
    assert!(offset_of!(Stage, count) == 48 && offset_of!(Stage, opencl) == 52);
    assert!(offset_of!(Stage, info) == 56 && offset_of!(Stage, shader) == 64);
    assert!(offset_of!(Stage, error) == 72 && offset_of!(Stage, capacity) == 80);
};

impl Stage {
    /// Translate a fixture without external functions or specialized constants.
    /// Preserve the translator's partial metadata on failure.
    ///
    /// # Safety
    /// Supply a live V3D device or null for offline compilation. Release
    /// any non-null shader with ralloc_free after its last use.
    #[cfg(any(feature = "compiler-test", native_module_test))]
    pub unsafe fn translate_module(
        device: Handle,
        bytes: &[u8],
        name: &CStr,
        opencl: bool,
        varyings: &mut Varyings,
        error: &mut [u8],
    ) -> (Handle, Info) {
        let input = Input {
            device,
            bitcode: bytes.as_ptr(),
            size: bytes.len(),
            name: name.as_ptr(),
            constants: None,
            linked: core::ptr::null(),
            count: 0,
            opencl,
        };
        let mut info = core::mem::MaybeUninit::uninit();
        // SAFETY: The caller retains the device and lends disjoint slices.
        // translate initializes the entire info record before parsing.
        unsafe {
            let shader = translate(
                input,
                Some(varyings),
                info.as_mut_ptr(),
                error.as_mut_ptr().cast(),
                error.len(),
            );
            (shader, info.assume_init())
        }
    }

    /// # Safety
    /// Keep the device, name, bitcode, selected constants and linked functions
    /// readable through translation. Lend disjoint writable info, shader and
    /// diagnostic slots. The caller owns the returned NIR root on success.
    pub unsafe fn translate(self, varyings: &mut Varyings) -> bool {
        let input = Input {
            device: self.device,
            bitcode: self.bitcode,
            size: self.size,
            name: self.name,
            // SAFETY: A non-null table stays immutable throughout this call.
            constants: unsafe { self.constants.as_ref() },
            linked: self.linked,
            count: self.count,
            opencl: self.opencl,
        };
        // SAFETY: The retained job lends its exclusive unpublished outputs
        // until the completed shader or a null failure result is installed.
        unsafe {
            let shader = translate(input, Some(varyings), self.info, self.error, self.capacity);
            self.shader.write(shader);
            !shader.is_null()
        }
    }
}

struct Input<'a> {
    device: Handle,
    bitcode: *const u8,
    size: usize,
    name: *const c_char,
    constants: Option<&'a Constants>,
    linked: *const Linked,
    count: u32,
    opencl: bool,
}

/// # Safety
/// Supply a live device or null for offline compilation, readable bitcode,
/// a C name and count live linked descriptors as in air2nir.h. Constants
/// and linked inputs remain immutable. The optional initialized varying
/// table, writable info record and diagnostic buffer of capacity bytes
/// must be disjoint from the inputs and exclusively lent until return.
/// An empty descriptor array may use a null pointer.
unsafe fn translate(
    input: Input<'_>,
    vary: Option<&mut Varyings>,
    info: *mut Info,
    error: *mut c_char,
    capacity: usize,
) -> Handle {
    let Input {
        device,
        bitcode,
        size,
        name,
        constants,
        linked,
        count,
        opencl,
    } = input;
    // SAFETY: Zero initializes every scalar, flag and array, including
    // padding in the caller's C record. Clear both outputs before parsing.
    let (info, error) = unsafe {
        info.write_bytes(0, 1);
        (
            &mut *info,
            Cell::new(Some(storage::diagnostic(error, capacity))),
        )
    };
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
                error: &error,
                device,
                name,
                constants,
                linked,
                module,
            };
            air2nir::prepare(&mut job, &mut info.function_constants)?;
            job.emit(info, vary, opencl)
        });
    match result {
        Ok(shader) => shader,
        Err(message) => {
            if let Some(message) = message {
                error.take().unwrap_or_default().push(message.to_bytes());
            }
            null_mut()
        }
    }
}
