//! Pre-optimization vertex, fragment and XR comparisons from
//! tests/graphics/test_attributes_nir.c at 1666b124 and compiler_abi.c at a0a00731.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h,nir_builder_opcodes_h.py}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::{Scratch, attributes, instructions};
use crate::nir_ffi::{Kind, ShaderPrefix, nir_shader_clone, pectin_glsl_vector_type, ralloc_free};
use crate::sampling_nir::{
    Alu, Def,
    imageblock::{pectin_ib_f2f32, pectin_ib_store_var},
    instruction::pectin_nir_stage,
};
use core::ffi::CStr;
use pectin_graphics_v3d::compiler::{Builder, OfflineDevice, serialize_nir, set_variable_location};

#[repr(u32)]
#[derive(Clone, Copy)]
enum Type {
    Uint,
    Int,
    Float,
    Half,
}

// SAFETY: compiler_abi.c checks the stages and base types and provides
// Mesa's inline builder addresses. The device storage belongs to this process.
unsafe extern "C" {
    fn pectin_fixture_device() -> Scratch;
    safe static pectin_sample_inline_load_vertex_id:
        for<'a> unsafe extern "C" fn(Alu<'a>) -> Option<Def<'a>>;
    safe static pectin_sample_inline_load_base_vertex:
        for<'a> unsafe extern "C" fn(Alu<'a>) -> Option<Def<'a>>;
    safe static pectin_sample_inline_f2f16:
        for<'a> unsafe extern "C" fn(Alu<'a>, Def<'a>) -> Option<Def<'a>>;
}

struct Shader(Builder);

impl Shader {
    fn new(name: &CStr, fragment: bool) -> Self {
        let stage = if fragment { 4 } else { 0 };
        // SAFETY: The device and GLSL types stay live for the entire
        // workload. Mesa copies the name into the new shader's arena.
        Self(unsafe { Builder::for_stage(pectin_fixture_device(), stage, name) })
    }

    fn builder(&mut self) -> Alu<'_> {
        // SAFETY: The exclusive borrow keeps this builder stationary.
        unsafe { Alu::borrow(&mut self.0) }
    }

    fn lower(self, kind: Kind, variant: u32, step: u32) -> usize {
        let mask = if matches!(kind, Kind::Xr) { step } else { 0 };
        let reference = self.0.shader();
        // SAFETY: No shader pointers escape construction. A null parent
        // gives the independent clone its own ralloc root.
        let lowered = unsafe { nir_shader_clone(core::ptr::null_mut(), reference) };
        assert!(!lowered.is_null());
        // SAFETY: Complete each pass on its private shader before starting
        // another. The reference and production graphs never alias.
        unsafe {
            match kind {
                Kind::Base => {
                    instructions::expected(reference, kind, 0);
                    instructions::run(lowered, kind, 0).unwrap();
                    attributes::reference::point(reference);
                    attributes::point(lowered);
                }
                Kind::Point => {
                    attributes::reference::stencil(reference, step);
                    attributes::stencil(lowered, step);
                    instructions::expected(reference, kind, 0);
                    instructions::run(lowered, kind, 0).unwrap();
                }
                Kind::Xr => {
                    let expected = instructions::expected(reference, kind, mask);
                    let result = instructions::lower(lowered, kind, mask);
                    assert_eq!(
                        result, expected,
                        "XR output state mismatch variant={variant} mask={mask}"
                    );
                }
                _ => unreachable!(),
            }
        }
        let (expected, original) = serialize(reference);
        let (actual, port) = serialize(lowered);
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
        // SAFETY: Both serializations have copied their bytes. This is
        // the last use of each independent shader root.
        unsafe {
            ralloc_free(reference);
            ralloc_free(lowered);
        }
        expected.len()
    }
}

fn serialize(shader: Scratch) -> (Vec<u8>, (u64, bool)) {
    // SAFETY: Both passes are complete. Read discard only in a fragment shader.
    unsafe {
        let data = serialize_nir(shader).unwrap();
        assert!(!data.is_empty() && data.len() <= isize::MAX as usize);
        let info = shader.cast::<ShaderPrefix>();
        let discard = pectin_nir_stage(shader) == 4 && (*info).fragment_flags & 1 != 0;
        (data.to_vec(), ((*info).outputs_written, discard))
    }
}

fn variable(b: Alu<'_>, output: bool, location: u32, ty: Type, channels: u32) -> Scratch {
    let name = if output { c"out" } else { c"input" };
    // SAFETY: Each case selects a supported scalar or vector. Mesa borrows
    // the builder's shader and owns this new variable through serialization.
    unsafe {
        let builder = &*b.nir.cast::<Builder>();
        let ty = pectin_glsl_vector_type(ty as u32, channels);
        let var = builder.varying(!output, ty, name.as_ptr());
        set_variable_location(var, location as i32);
        if output {
            (*builder.shader().cast::<ShaderPrefix>()).outputs_written |= 1 << location;
        }
        var
    }
}

fn output<'a>(b: Alu<'a>, location: u32, ty: Type, channels: u32, value: Def<'a>) {
    // SAFETY: Each case supplies a matching SSA vector and output type.
    unsafe {
        let variable = variable(b, true, location, ty, channels);
        pectin_ib_store_var(b.nir, variable, value, (1 << channels) - 1);
    }
}

fn vertex(variant: u32, sample: u32, size: f32) -> usize {
    let mut shader = Shader::new(c"attributes", false);
    let b = shader.builder();
    // SAFETY: All three system values are scalar vertex inputs. Preserve
    // both separate base-vertex loads, including their original order.
    let id = unsafe {
        let mut id = pectin_sample_inline_load_vertex_id(b).expect("vertex ID");
        if variant & 1 != 0 {
            id = b.iadd(
                id,
                pectin_sample_inline_load_base_vertex(b).expect("base vertex"),
            );
            id = b.isub(
                id,
                pectin_sample_inline_load_base_vertex(b).expect("base vertex"),
            );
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
                pectin_sample_inline_f2f16(b, value).expect("half conversion")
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
                pectin_sample_inline_f2f16(b, value).expect("half conversion")
            }),
            3 => output(b, 12, Type::Float, 2, b.vec2(value, value)),
            _ => unreachable!(),
        }
    }
    shader.lower(Kind::Base, variant, sample)
}

fn fragment(variant: u32, step: u32) -> usize {
    let mut shader = Shader::new(c"attributes", true);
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
            let input = variable(b, false, location, ty, channels);
            let sum = b.fadd(attributes::load(b, input), attributes::load(b, input));
            if coord == 4 {
                pectin_ib_f2f32(b.nir, sum).expect("coordinate widening")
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
    let mut shader = Shader::new(c"BGR10_XR", true);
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
        let mut lanes: [_; 4] = core::array::from_fn(|i| {
            Some(b.tile_component(b.imm_int(i32::from(variant == Other)), i as u32))
        });
        let color = b.vector(&mut lanes[..count as usize]);
        let (ty, value) = match variant {
            Half => (
                Type::Half,
                pectin_sample_inline_f2f16(b, color).expect("half conversion"),
            ),
            Uint => (Type::Uint, b.f2u32(color)),
            _ => (Type::Float, color),
        };
        let location = if variant == Other { 5 } else { 4 };
        let out = variable(b, true, location, ty, count);
        pectin_ib_store_var(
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
            pectin_ib_store_var(b.nir, out, b.imm_vec4(-1., 0.5, 1.5, 0.), 15);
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
