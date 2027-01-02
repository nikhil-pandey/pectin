//! Mesa boundary for the local shader comparison executable. The reference
//! constructs its own NIR from the same probe, without borrowing Rust's IR.
use super::{Builder, Def, Ptr, VariableKind};
use crate::pipeline_ffi::MesaBuilder;
use crate::runtime::report::Report;
use core::ffi::c_char;
use core::mem::{MaybeUninit, offset_of};

mod cases;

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
        probe: Probe,
        reference: *mut Ptr,
    ) -> Builder<'_>;
    fn pectin_color_undef<'a>(builder: Builder<'a>, components: u32) -> Def<'a>;
    fn pectin_compare_color_probe(builder: Builder<'_>, reference: Ptr, complete: bool) -> bool;
    fn pectin_color_message(error: bool, message: *const c_char);
}

fn message(error: bool, args: core::fmt::Arguments<'_>) {
    let report = Report::<256>::new(args);
    // SAFETY: The fixture consumes the live, terminated text synchronously.
    unsafe { pectin_color_message(error, report.text().as_ptr()) };
}

impl<'a> Builder<'a> {
    fn undef(self, components: u32) -> Def<'a> {
        assert!(matches!(components, 1 | 2 | 4));
        // SAFETY: This shader owns the fresh 32-bit value until comparison.
        unsafe { pectin_color_undef(self, components) }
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
        let mut storage = MaybeUninit::uninit();
        let mut reference = core::ptr::null_mut();
        // SAFETY: The runner owns Mesa's initialized type singleton. The native
        // fixture creates two disjoint shaders, lending the exclusive stack
        // slot for the Rust builder and returning the opaque reference root.
        let builder = unsafe { pectin_begin_color_probe(&mut storage, probe, &mut reference) };
        probe.emit(builder);
        let complete = matches!(operation, Operation::Vertex | Operation::Fragment);
        // SAFETY: Both shader roots are live. Comparison consumes both and
        // frees their allocations. No definitions or builders escape emission.
        if !unsafe { pectin_compare_color_probe(builder, reference, complete) } {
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
