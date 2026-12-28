//! Compile the fixed V3D programs independently of the application shader compiler.
//! Adapted from graphics/metal/shaders/compile.cpp at fa7c578.
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

mod nir;
mod recipes;

use nir::{Compiler, Program};
use recipes::{Operation, Surface};
use std::io::{self, Write};

impl Program {
    fn emit(&self, out: &mut impl Write, role: &str, name: &str) -> io::Result<()> {
        write!(out, r#","{role}":{{"name":"{name}","code":["#)?;
        for word in self.words() {
            write!(out, r#""{word:016x}","#)?;
        }
        // Include the prefetch word in the manifest checksum.
        write!(out, r#""0000000000000000"],"uniforms":["#)?;
        for (index, (binding, value)) in self.uniforms().enumerate() {
            if index != 0 {
                write!(out, ",")?;
            }
            write!(out, "[{binding},{value}]")?;
        }
        write!(out, r#"],"state":["#)?;
        for (index, value) in self.state().iter().enumerate() {
            if index != 0 {
                write!(out, ",")?;
            }
            write!(out, "{value}")?;
        }
        write!(out, "]}}")
    }
}

fn compile(compiler: &mut Compiler<'_>, out: &mut impl Write) -> io::Result<()> {
    use Surface::*;
    let pipelines = [
        ("quad_solid", "p2d_solid", "p2d_solid", Solid, false),
        ("quad_bgra", "p2d_tex", "p2d_tex_bgra", Bgra, false),
        ("quad_half", "p2d_r16f", "p2d_tex_rgba16f", Half, false),
        ("quad_xr", "p2d_xr10", "p2d_tex_xr10_2p", Xr, false),
        ("quad_mask", "p2d_a8", "p2d_tex_a8", Mask, false),
        ("quad_sampler", "p2d_tmu", "p2d_tmu", Sampler, false),
        ("mesh_lit", "p3d_lit", "p3d_lit", Solid, true),
        ("mesh_texture", "p3d_tex", "p3d_tex", Bgra, true),
        ("mesh_sampler", "p3d_tmu", "p3d_tmu", Sampler, true),
    ];
    for (name, base, pixel, surface, mesh) in pipelines {
        let shader = if mesh {
            recipes::shade(surface)
        } else {
            recipes::composite(surface)
        };
        let fs = format!("{pixel}_fs");
        let cs = format!("{base}_cs");
        let vs = format!("{base}_vs");
        let fragment = compiler.compile(&fs, shader, None)?;
        // Only the render shader needs the varyings consumed by the fragment stage.
        let mut coord = compiler.compile(&cs, recipes::vertex(mesh), None)?;
        let mut vertex = compiler.compile(&vs, recipes::vertex(mesh), Some(&fragment))?;
        compiler.layout(base, &mut coord, &mut vertex)?;
        write!(out, r#"{{"pipeline":"{name}""#)?;
        coord.emit(out, "coordinate", &cs)?;
        vertex.emit(out, "vertex", &vs)?;
        fragment.emit(out, "fragment", &fs)?;
        writeln!(out, "}}")?;
    }

    for op in [Operation::Saxpy, Operation::Fill] {
        let name = op.name().to_str().expect("static ASCII kernel name");
        let kernel = compiler.compile(name, recipes::compute(op), None)?;
        write!(out, r#"{{"kernel":"{name}""#)?;
        kernel.emit(out, "compute", name)?;
        writeln!(out, "}}")?;
    }
    out.flush()
}
