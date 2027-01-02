//! Pre-optimization vertex, fragment and XR comparisons from
//! tests/graphics/test_attributes_nir.c at 1666b124.
use super::{Ops, Scratch, attributes, instructions};
use crate::nir_ffi::Kind;
use crate::sampling_nir::{Alu, Def};
use core::ffi::{CStr, c_char};
use core::mem::offset_of;
use pectin_graphics_v3d::compiler::OfflineDevice;

#[repr(u32)]
#[derive(Clone, Copy)]
enum Type {
    Uint,
    Int,
    Float,
    Half,
}

#[repr(C)]
struct Graphs {
    original: Scratch,
    clone: Scratch,
    reference: Scratch,
    lowered: Scratch,
    ops: &'static Ops,
}

const _: () = {
    assert!(size_of::<Graphs>() == 40 && offset_of!(Graphs, ops) == 32);
};

// SAFETY: compiler_abi.c owns the two private jobs and Mesa's inline
// builders. Both shaders have independent ralloc ownership. V3D returns
// one malloc allocation for each successful serialization.
unsafe extern "C" {
    fn pectin_fixture_device() -> Scratch;
    fn pectin_attribute_create(name: *const c_char, fragment: bool) -> Scratch;
    fn pectin_attribute_builder<'a>(pair: Scratch) -> Alu<'a>;
    fn pectin_attribute_clone(pair: Scratch, mask: u32) -> Graphs;
    fn pectin_attribute_outputs(shader: Scratch, discard: &mut bool) -> u64;
    fn pectin_attribute_variable(
        b: Scratch,
        output: bool,
        location: u32,
        ty: Type,
        channels: u32,
    ) -> Scratch;
    fn pectin_attribute_vertex<'a>(b: Scratch) -> Def<'a>;
    fn pectin_attribute_base<'a>(b: Scratch) -> Def<'a>;
    fn pectin_attribute_load<'a>(b: Scratch, variable: Scratch) -> Def<'a>;
    fn pectin_attribute_half<'a>(b: Scratch, value: Def<'a>) -> Def<'a>;
    fn pectin_attribute_float<'a>(b: Scratch, value: Def<'a>) -> Def<'a>;
    fn pectin_attribute_store(b: Scratch, variable: Scratch, value: Def<'_>, mask: u32);
    fn pectin_attribute_fetch<'a>(b: Scratch, target: Def<'a>, component: u32) -> Def<'a>;
    fn pectin_attribute_vector<'a>(b: Scratch, values: &mut [Def<'a>; 4], count: u32) -> Def<'a>;
    fn pectin_nir_serialize(shader: Scratch, size: &mut usize) -> Scratch;
    fn ralloc_free(allocation: Scratch);
    fn free(allocation: Scratch);
}

struct Shader(Scratch);

impl Shader {
    fn new(name: &CStr, fragment: bool) -> Self {
        // SAFETY: The offline device is live, and Mesa copies the name.
        Self(unsafe { pectin_attribute_create(name.as_ptr(), fragment) })
    }

    fn builder(&self) -> Alu<'_> {
        // SAFETY: No traversal starts until construction finishes. The
        // stationary builder and its table belong to this job.
        unsafe { pectin_attribute_builder(self.0) }
    }

    fn lower(self, kind: Kind, variant: u32, step: u32) -> usize {
        let mask = if matches!(kind, Kind::Xr) { step } else { 0 };
        // SAFETY: The original builder is no longer borrowed. Its shader
        // and the clone receive disjoint builders and traversal state.
        let graphs = unsafe { pectin_attribute_clone(self.0, mask) };
        let ops = graphs.ops;
        // SAFETY: Each stage selects the same initialized shader in both
        // jobs. Complete each pass before acquiring the next cursor.
        unsafe {
            match kind {
                Kind::Base => {
                    instructions::expected(ops.open, graphs.original, kind, 0);
                    instructions::run(ops.open, graphs.clone, kind).unwrap();
                    attributes::point(ops.attributes, graphs.original);
                    ops.attributes.point(graphs.clone);
                }
                Kind::Point => {
                    attributes::stencil(ops.attributes, graphs.original, step);
                    ops.attributes.stencil(graphs.clone, step);
                    instructions::expected(ops.open, graphs.original, kind, 0);
                    instructions::run(ops.open, graphs.clone, kind).unwrap();
                }
                Kind::Xr => {
                    let expected = instructions::expected(ops.open, graphs.original, kind, mask);
                    let result = instructions::lower(ops.open, graphs.clone, kind);
                    assert_eq!(
                        result, expected,
                        "XR output state mismatch variant={variant} mask={mask}"
                    );
                }
                _ => unreachable!(),
            }
        }
        let (expected, original) = serialize(graphs.reference);
        let (actual, port) = serialize(graphs.lowered);
        let stage = if matches!(kind, Kind::Base) {
            "vertex"
        } else {
            "fragment"
        };
        assert!(
            actual == expected && original == port,
            "render attribute mismatch stage={stage} variant={variant} step={step} bytes={}/{}",
            expected.len(),
            actual.len()
        );
        // SAFETY: Both serializations have copied their bytes. The shader
        // roots are independent. The pair itself was allocated with calloc.
        unsafe {
            ralloc_free(graphs.reference);
            ralloc_free(graphs.lowered);
            free(self.0);
        }
        expected.len()
    }
}

fn serialize(shader: Scratch) -> (Vec<u8>, (u64, bool)) {
    let mut size = 0;
    let mut discard = false;
    // SAFETY: Both jobs are idle. Read discard only for fragment shaders.
    // Copy the entire initialized blob before freeing the returned buffer.
    unsafe {
        let data = pectin_nir_serialize(shader, &mut size);
        assert!(!data.is_null() && size != 0 && size <= isize::MAX as usize);
        let bytes = core::slice::from_raw_parts(data.cast(), size).to_vec();
        let outputs = pectin_attribute_outputs(shader, &mut discard);
        free(data);
        (bytes, (outputs, discard))
    }
}

fn output<'a>(b: Alu<'a>, location: u32, ty: Type, channels: u32, value: Def<'a>) {
    // SAFETY: Each case supplies a matching SSA vector and output type.
    unsafe {
        let variable = pectin_attribute_variable(b.nir, true, location, ty, channels);
        pectin_attribute_store(b.nir, variable, value, (1 << channels) - 1);
    }
}

fn vertex(variant: u32, sample: u32, size: f32) -> usize {
    let shader = Shader::new(c"attributes", false);
    let b = shader.builder();
    // SAFETY: All three system values are scalar vertex inputs. Preserve
    // both separate base-vertex loads, including their original order.
    let id = unsafe {
        let mut id = pectin_attribute_vertex(b.nir);
        if variant & 1 != 0 {
            id = b.iadd(id, pectin_attribute_base(b.nir));
            id = b.isub(id, pectin_attribute_base(b.nir));
        }
        id
    };
    output(b, 32, Type::Int, 1, id);
    let position = (variant >> 1) & 3;
    if position != 0 {
        let channels = if position == 2 { 3 } else { 4 };
        let value = b.trim(b.imm_vec4(0.1, 0.2, 0.5, 1.), channels);
        if position == 3 {
            // SAFETY: Widening and narrowing keep the vector shape.
            output(b, 0, Type::Half, channels, unsafe {
                pectin_attribute_half(b.nir, value)
            });
        } else {
            output(b, 0, Type::Float, channels, value);
        }
    }
    let point = variant >> 3;
    if point != 0 {
        let value = b.imm_float(size);
        match point {
            1 => output(b, 12, Type::Float, 1, value),
            // SAFETY: This is the live scalar from the same vertex builder.
            2 => output(b, 12, Type::Half, 1, unsafe {
                pectin_attribute_half(b.nir, value)
            }),
            3 => output(b, 12, Type::Float, 2, b.vec2(value, value)),
            _ => unreachable!(),
        }
    }
    shader.lower(Kind::Base, variant, sample)
}

fn fragment(variant: u32, step: u32) -> usize {
    let shader = Shader::new(c"attributes", true);
    let b = shader.builder();
    let coord = variant >> 3;
    let mut color = b.imm_vec4(0., 0., 0., 1.);
    if coord != 0 {
        let channels = if coord == 3 { 3 } else { 2 };
        let ty = if coord == 4 { Type::Half } else { Type::Float };
        let location = if coord == 2 { 32 } else { 25 };
        // SAFETY: The declared input remains linked across both loads.
        // Only a half input needs widening before selecting its first lanes.
        let value = unsafe {
            let input = pectin_attribute_variable(b.nir, false, location, ty, channels);
            let sum = b.fadd(
                pectin_attribute_load(b.nir, input),
                pectin_attribute_load(b.nir, input),
            );
            if coord == 4 {
                pectin_attribute_float(b.nir, sum)
            } else {
                sum
            }
        };
        color = b.vec4(
            b.channel(value, 0),
            b.channel(value, 1),
            b.imm_float(0.),
            b.imm_float(1.),
        );
    }
    output(b, 4, Type::Float, 4, color);
    if variant & 1 != 0 {
        output(b, 1, Type::Int, 1, b.imm_int(0xa5));
    }
    if variant & 2 != 0 {
        output(b, 3, Type::Int, 1, b.imm_int(3));
    }
    if variant & 4 != 0 {
        output(b, 0, Type::Float, 1, b.imm_float(0.25));
    }
    shader.lower(Kind::Point, variant, step)
}

#[derive(Clone, Copy, PartialEq)]
enum Xr {
    Rgb,
    Rgba,
    Repeat,
    Rg,
    Half,
    Uint,
    Partial,
    Other,
}

fn xr(variant: Xr, mask: u32) -> usize {
    use Xr::*;
    let shader = Shader::new(c"BGR10_XR", true);
    let b = shader.builder();
    let count = match variant {
        Rgb => 3,
        Rg => 2,
        _ => 4,
    };
    // SAFETY: Fetch all four lanes, including alpha for RGB, then lend
    // only the selected prefix to Mesa. Partial and repeated stores keep
    // the same fragment output linked throughout.
    unsafe {
        let mut lanes = core::array::from_fn(|i| {
            pectin_attribute_fetch(b.nir, b.imm_int(i32::from(variant == Other)), i as u32)
        });
        let color = pectin_attribute_vector(b.nir, &mut lanes, count);
        let (ty, value) = match variant {
            Half => (Type::Half, pectin_attribute_half(b.nir, color)),
            Uint => (Type::Uint, b.f2u32(color)),
            _ => (Type::Float, color),
        };
        let location = if variant == Other { 5 } else { 4 };
        let out = pectin_attribute_variable(b.nir, true, location, ty, count);
        pectin_attribute_store(
            b.nir,
            out,
            value,
            if variant == Partial {
                5
            } else {
                (1 << count) - 1
            },
        );
        if variant == Repeat {
            pectin_attribute_store(b.nir, out, b.imm_vec4(-1., 0.5, 1.5, 0.), 15);
        }
    }
    shader.lower(Kind::Xr, variant as u32, mask)
}

// SAFETY: Sole executable entry in the offline attribute link.
#[unsafe(export_name = "main")]
extern "C" fn run() -> i32 {
    use Xr::*;
    // SAFETY: The process owns unused device storage until every shader
    // and compiler job has been released.
    let Some(device) = (unsafe { OfflineDevice::open(pectin_fixture_device()) }) else {
        return 1;
    };
    let mut cases = 0;
    let mut bytes = 0;
    let sizes = [
        -1.,
        -0.,
        0.03,
        0.0625,
        0.5,
        1.,
        511.,
        1000.,
        f32::INFINITY,
        f32::NAN,
    ];
    for variant in 0..32 {
        for (sample, size) in sizes.into_iter().enumerate() {
            bytes += vertex(variant, sample as u32, size);
            cases += 1;
        }
    }
    for variant in 0..40 {
        for step in 0..=8 {
            bytes += fragment(variant, step);
            cases += 1;
        }
    }
    for variant in [Rgb, Rgba, Repeat, Rg, Half, Uint, Partial, Other] {
        for mask in 0..16 {
            bytes += xr(variant, mask);
            cases += 1;
        }
    }
    drop(device);
    println!("Render attributes matched {cases} shaders ({bytes} bytes)");
    0
}
