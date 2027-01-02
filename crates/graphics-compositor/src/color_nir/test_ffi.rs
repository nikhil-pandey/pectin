//! Mesa boundary for the local shader comparison executable. The reference
//! constructs its own NIR from the same probe, without borrowing Rust's IR.
//! Blob storage from Mesa 26.3.2 src/util/blob.h, © 2014 Intel Corporation.
//! src/compiler/nir/nir_serialize.h, © 2017 Connor Abbott.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{Builder, Def, Ptr, Variable, VariableKind, require};
use crate::runtime::report::Report;
use crate::v3d::ShaderBuilder;
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::mem::offset_of;
use core::ptr::null_mut;

mod cases;
mod reference;

// Preserve the operation numbers used in mismatch reports.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
enum Operation {
    Program,
    CopyOpcodes,
    Matrix,
    Texture,
    Round,
    Blend,
    Fetch,
    FetchZero,
    Bilinear,
    Sample,
    Blur,
    Tile,
    BoxFilter,
    Stages,
    Vertex,
    Fragment,
}

#[derive(Clone, Copy)]
struct Probe {
    operation: Operation,
    value: u32,
    key: u64,
    stage: u32,
    raw: bool,
}

#[repr(C)]
#[derive(Default)]
struct Blob {
    data: *mut c_void,
    allocated: usize,
    size: usize,
    fixed: bool,
    out_of_memory: bool,
}

const _: () = {
    assert!(size_of::<Blob>() == 32 && align_of::<Blob>() == 8);
    assert!(offset_of!(Blob, data) == 0 && offset_of!(Blob, allocated) == 8);
    assert!(offset_of!(Blob, size) == 16 && offset_of!(Blob, fixed) == 24);
    assert!(offset_of!(Blob, out_of_memory) == 25);
};

// SAFETY: compositor_abi.c provides the independent texture operations and
// inline Mesa addresses. mfv3d_shader_abi.c verifies the blob layout.
unsafe extern "C" {
    fn glsl_type_singleton_init_or_ref();
    fn glsl_type_singleton_decref();
    fn nir_variable_create(shader: Ptr, mode: u32, ty: *const c_void, name: *const c_char) -> Ptr;
    fn pectin_reference_txl<'a>(builder: Builder<'a>, xy: Def<'a>) -> Def<'a>;
    fn pectin_reference_tlb<'a>(builder: Builder<'a>, target: u32, component: u32) -> Def<'a>;
    safe static pectin_color_undef: unsafe extern "C" fn(Ptr, u32, u32) -> Ptr;
    safe static pectin_color_validate: unsafe extern "C" fn(Ptr, *const c_char);
    fn blob_init(blob: &mut Blob);
    fn nir_serialize(blob: &mut Blob, shader: Ptr, strip: bool);
    safe static pectin_color_finish: unsafe extern "C" fn(&mut Blob);
    fn ralloc_free(root: Ptr);
    fn memcmp(a: *const c_void, b: *const c_void, size: usize) -> i32;
    #[cfg_attr(target_os = "macos", link_name = "__stderrp")]
    #[cfg_attr(not(target_os = "macos"), link_name = "stderr")]
    static mut STDERR: Ptr;
    #[cfg_attr(target_os = "macos", link_name = "__stdoutp")]
    #[cfg_attr(not(target_os = "macos"), link_name = "stdout")]
    static mut STDOUT: Ptr;
    fn fprintf(stream: Ptr, format: *const c_char, ...) -> i32;
    fn exit(status: i32) -> !;
}

fn message(error: bool, args: core::fmt::Arguments<'_>) {
    let report = Report::<256>::new(args);
    // SAFETY: The fixture owns its output streams. The terminated message
    // remains live for the single string argument to fprintf.
    unsafe {
        let stream = if error { STDERR } else { STDOUT };
        fprintf(stream, c"%s\n".as_ptr(), report.text().as_ptr());
        if error {
            exit(1);
        }
    }
}

/// # Safety
/// Transfer two independent, live shader roots with no remaining borrows.
unsafe fn compare(actual: Ptr, reference: Ptr, complete: bool) -> bool {
    let (left, right) = if complete {
        (c"reference compositor shader", c"Rust compositor shader")
    } else {
        (c"compositor color", c"compositor color")
    };
    let mut a = Blob::default();
    let mut b = Blob::default();
    // SAFETY: The two blobs own their buffers until finish. Successful writes
    // initialize exactly size bytes. No shader references escape validation.
    unsafe {
        pectin_color_validate(reference, left.as_ptr());
        pectin_color_validate(actual, right.as_ptr());
        blob_init(&mut a);
        blob_init(&mut b);
        nir_serialize(&mut a, reference, false);
        nir_serialize(&mut b, actual, false);
        let equal = !a.out_of_memory
            && !b.out_of_memory
            && a.size != 0
            && a.size == b.size
            && memcmp(a.data, b.data, a.size) == 0;
        pectin_color_finish(&mut a);
        pectin_color_finish(&mut b);
        ralloc_free(reference);
        ralloc_free(actual);
        equal
    }
}

// Reference bindings use their own Mesa locations, independent of VariableKind.
#[repr(u32)]
enum Binding {
    Attribute0,
    Attribute1,
    Attribute2,
    Position,
    Varying0,
    Varying1,
    Result0,
    Result1,
}

impl<'a> Builder<'a> {
    fn reference_io(
        self,
        binding: Binding,
        input: bool,
        width: u32,
        name: &'static CStr,
    ) -> Variable<'a> {
        require(matches!(width, 1 | 2 | 4));
        let smooth = input && matches!(binding, Binding::Varying0 | Binding::Varying1);
        let location = [15, 16, 17, 0, 32, 33, 4, 5][binding as usize];
        // SAFETY: The shader holds the type singletons. Mesa copies the
        // static name into a fresh variable and owns all its storage.
        let ptr = unsafe {
            let ty = if width == 1 {
                (&raw const super::glsl_type_builtin_uint).cast()
            } else {
                super::glsl_vec_type(width)
            };
            let var =
                nir_variable_create(self.shader(), if input { 4 } else { 8 }, ty, name.as_ptr());
            super::pectin_color_location(var, location, smooth);
            var
        };
        Variable(ptr, PhantomData)
    }

    fn reference_txl(self, xy: Def<'a>) -> Def<'a> {
        // SAFETY: The reference passes a two-component coordinate from this shader.
        unsafe { pectin_reference_txl(self, xy) }
    }

    fn reference_tlb(self, target: u32, component: u32) -> Def<'a> {
        // SAFETY: The fixture bounds-checks the target and scalar component.
        unsafe { pectin_reference_tlb(self, target, component) }
    }

    fn undef(self, components: u32) -> Def<'a> {
        assert!(matches!(components, 1 | 2 | 4));
        // SAFETY: This shader owns the fresh 32-bit value until comparison.
        Def(
            unsafe { pectin_color_undef(self.nir, components, 32) },
            PhantomData,
        )
    }
}

impl Probe {
    fn build(self, reference: bool) -> Ptr {
        let fragment = self.operation != Operation::Vertex;
        // SAFETY: The single-threaded workload owns the singleton reference.
        // A null device selects the shared V3D compiler options in both paths.
        let mut storage = unsafe {
            match (self.operation, reference) {
                (Operation::Fragment, true) => ShaderBuilder::for_stage(null_mut(), 4, c"mfws_fs"),
                (Operation::Vertex, true) => ShaderBuilder::for_stage(null_mut(), 0, c"mfws_vs"),
                (Operation::Vertex | Operation::Fragment, false) => {
                    Builder::stage(null_mut(), fragment)
                }
                _ => ShaderBuilder::for_stage(null_mut(), 4, c"mfws_color"),
            }
        };
        let root = storage.shader();
        let builder = Builder::new(&mut storage);
        if reference {
            reference::emit(builder, self);
        } else {
            self.emit(builder);
        }
        // The Mesa shader outlives the temporary builder and its stack slot.
        root
    }
}

struct Checks {
    count: u32,
}

impl Checks {
    fn compare(&mut self, operation: Operation, value: u32, key: u64, stage: u32, raw: bool) {
        assert!(stage < 2);
        let probe = Probe {
            operation,
            value,
            key,
            stage,
            raw,
        };
        let reference = probe.build(true);
        let actual = probe.build(false);
        let complete = matches!(operation, Operation::Vertex | Operation::Fragment);
        // SAFETY: Both shader roots are live. Comparison consumes both and
        // frees their allocations. No definitions or builders escape emission.
        if !unsafe { compare(actual, reference, complete) } {
            if complete {
                message(
                    true,
                    format_args!("complete compositor NIR mismatch key={key:x}"),
                );
            } else {
                message(
                    true,
                    format_args!(
                        "compositor NIR mismatch op={} value={value:x} key={key:x} stage={stage} raw={}",
                        operation as u32,
                        u32::from(raw)
                    ),
                );
            }
        }
        self.count += 1;
    }
}

// SAFETY: The graphics runner links this as the executable's only entry point.
#[unsafe(export_name = "main")]
extern "C" fn color_nir() -> i32 {
    // SAFETY: This single-threaded process owns all of the shader builders.
    unsafe { glsl_type_singleton_init_or_ref() };
    Checks { count: 0 }.run();
    // SAFETY: Comparison released every Mesa shader, variable and definition.
    unsafe { glsl_type_singleton_decref() };
    0
}
