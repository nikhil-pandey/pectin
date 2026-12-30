//! Compile the fixed V3D programs independently of the application shader compiler.
//! Adapted from graphics/metal/shaders/compile.cpp at fa7c578.
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

mod digest;
mod link;
mod nir;
mod recipes;

use link::{Group, Record};
use nir::Compiler;
use recipes::{Operation, Surface};
use std::io::{self, Write};

fn run(mut compiler: Compiler<'_>) -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => {
            // Keep the record stream for the Python comparison and pin checks.
            let mut output = io::stdout().lock();
            compile(&mut compiler, |group| group.emit(&mut output))?;
            output.flush()
        }
        [manifest, output] => {
            let pins = link::manifest(&std::fs::read_to_string(manifest)?)?;
            let mut groups = Vec::new();
            compile(&mut compiler, |group| {
                groups.push(group);
                Ok(())
            })?;
            // Release all compiler resources before checking pins or publishing.
            drop(compiler);
            link::publish(groups, pins, output.as_ref())
        }
        _ => Err(io::Error::other(
            "Expected a shader manifest and output header",
        )),
    }
}

fn compile(
    compiler: &mut Compiler<'_>,
    mut accept: impl FnMut(Group) -> io::Result<()>,
) -> io::Result<()> {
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
        accept(Group::Pipeline(
            name,
            Box::new([
                Record::new(cs, &coord)?,
                Record::new(vs, &vertex)?,
                Record::new(fs, &fragment)?,
            ]),
        ))?;
    }

    for op in [Operation::Saxpy, Operation::Fill] {
        let name = op.name().to_str().expect("static ASCII kernel name");
        let kernel = compiler.compile(name, recipes::compute(op), None)?;
        accept(Group::Kernel(name, Record::new(name.into(), &kernel)?))?;
    }
    Ok(())
}
