//! Mesa boundary for the local shader comparison executable. The reference
//! constructs its own NIR from the same probe, without borrowing Rust's IR.
use super::{Builder, Def, Ptr, Variable, VariableKind};
use crate::pipeline_ffi::MesaBuilder;
use crate::runtime::report::Report;
use core::ffi::{CStr, c_char};
use core::mem::{MaybeUninit, offset_of};

mod cases;
mod reference;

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

// tests/graphics/test_color_nir.c checks the native layout.
#[derive(Clone, Copy)]
#[repr(C)]
struct Probe {
    operation: Operation,
    value: u32,
    key: u64,
    stage: u32,
    raw: bool,
}

const _: () = {
    assert!(size_of::<Operation>() == 4);
    assert!(size_of::<Probe>() == 24 && align_of::<Probe>() == 8);
    assert!(offset_of!(Probe, operation) == 0);
    assert!(offset_of!(Probe, value) == 4);
    assert!(offset_of!(Probe, key) == 8);
    assert!(offset_of!(Probe, stage) == 16);
    assert!(offset_of!(Probe, raw) == 20);
};

unsafe extern "C" {
    fn glsl_type_singleton_init_or_ref();
    fn glsl_type_singleton_decref();
    fn pectin_begin_color_probe(
        storage: &mut MaybeUninit<MesaBuilder>,
        fragment: bool,
        name: *const c_char,
        root: *mut Ptr,
    ) -> Builder<'_>;
    fn pectin_reference_io<'a>(
        builder: Builder<'a>,
        binding: u32,
        input: bool,
        width: u32,
        name: *const c_char,
    ) -> Variable<'a>;
    fn pectin_color_reference(probe: Probe) -> Ptr;
    fn pectin_color_undef<'a>(builder: Builder<'a>, components: u32) -> Def<'a>;
    fn pectin_compare_color_probe(actual: Ptr, reference: Ptr, complete: bool) -> bool;
    fn pectin_color_message(error: bool, message: *const c_char);
}

fn message(error: bool, args: core::fmt::Arguments<'_>) {
    let report = Report::<256>::new(args);
    // SAFETY: The fixture consumes the live, terminated text synchronously.
    unsafe { pectin_color_message(error, report.text().as_ptr()) };
}

// Mesa bindings in pectin_reference_io, independent of production VariableKind.
#[repr(u32)]
enum Binding {
    Attribute0,
    Attribute1,
    Attribute2,
    Position,
    Varying0,
    Varying1,
}

impl<'a> Builder<'a> {
    fn reference_io(
        self,
        binding: Binding,
        input: bool,
        width: u32,
        name: &'static CStr,
    ) -> Variable<'a> {
        // SAFETY: Mesa checks the field width and binding and borrows the
        // terminated name only while creating the variable for this shader.
        unsafe { pectin_reference_io(self, binding as u32, input, width, name.as_ptr()) }
    }

    fn undef(self, components: u32) -> Def<'a> {
        assert!(matches!(components, 1 | 2 | 4));
        // SAFETY: This shader owns the fresh 32-bit value until comparison.
        unsafe { pectin_color_undef(self, components) }
    }
}

impl Probe {
    fn build(self, reference: bool) -> Ptr {
        if reference && self.operation != Operation::Vertex {
            // SAFETY: The native reference owns a distinct shader. The runner
            // initializes Mesa before building either side of the comparison.
            return unsafe { pectin_color_reference(self) };
        }
        let mut storage = MaybeUninit::uninit();
        let mut root = core::ptr::null_mut();
        let fragment = self.operation != Operation::Vertex;
        let name = match (self.operation, reference) {
            (Operation::Vertex, true) => c"mfws_vs".as_ptr(),
            (Operation::Vertex | Operation::Fragment, false) => core::ptr::null(),
            _ => c"mfws_color".as_ptr(),
        };
        // SAFETY: Mesa initialized the singleton before this exclusive stack
        // slot was borrowed. A null name selects the production initializer.
        let builder = unsafe { pectin_begin_color_probe(&mut storage, fragment, name, &mut root) };
        if reference {
            reference::vertex(builder);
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
        if !unsafe { pectin_compare_color_probe(actual, reference, complete) } {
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
