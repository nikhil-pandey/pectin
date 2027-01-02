//! Captured Metal texture types and texture views. Both paths sample into
//! RGBA32Float using the same 4×4 compute dispatch or full-screen triangle.
use super::{
    Error, Run, Section, compute::Compute, device::Buffer, dump, lines, message, render, sscanf,
};
use crate::compiler_ffi::Bindings;
use crate::pass::{Texture, creation::Descriptor as Pass};
use crate::pass_ffi::{Buffer as Binding, DrawState};
use crate::render_ffi::Descriptor;
use crate::texture::Sampler;
use core::ffi::{CStr, c_char};

mod swizzle;
mod types;

struct Input<'a> {
    source: &'a Buffer,
    texture: Texture,
    sampler: Sampler,
    output: &'a Buffer,
    dimensions: [u32; 2],
}

impl Input<'_> {
    fn view(&self) -> Texture {
        let (handle, va) = self.source.address();
        Texture {
            handle,
            va,
            ..self.texture
        }
    }

    fn dispatch(&self, run: &mut Run, name: &str, kernel: &Compute, params: &[u32]) -> bool {
        let [w, h] = self.dimensions;
        let mut bindings = Bindings::empty();
        bindings.set_texture(0, self.view());
        bindings.set_buffer(0, self.output.binding(0, w * h * 16));
        if !params.is_empty() {
            bindings.set_buffer(
                1,
                Binding::upload(params.as_ptr().cast(), size_of_val(params) as u32),
            );
        }
        if self.sampler.valid != 0 {
            bindings.set_sampler(0, self.sampler);
        }
        // SAFETY: The source, output and optional upload remain live and
        // unborrowed for the synchronous dispatch.
        unsafe {
            kernel.run(
                run,
                name,
                &bindings,
                [w.div_ceil(4), h.div_ceil(4)],
                [4, 4],
                Some([w, h, 1]),
            )
        }
    }

    fn draw(
        &self,
        pipeline: &render::Pipeline,
        parameters: Option<&Buffer>,
        error: &mut Error,
    ) -> bool {
        let [w, h] = self.dimensions;
        let mut draw = DrawState::new(pipeline.raw(), w, h, 3, 3);
        draw.texture(0, self.view());
        draw.sampler(0, self.sampler);
        if let Some(buffer) = parameters {
            draw.fragment_buffer(0, buffer.binding(0, 16));
        }
        let mut pass = Pass::capture(w, h);
        pass.color_target(0, 125, self.output.address(), w * 16, 2, 1);
        // SAFETY: All descriptors refer to live BOs and the pipeline is
        // retained until this pass completes or aborts.
        unsafe { render::encode(&pass, error, |pass, error| draw.submit(pass, error)).is_some() }
    }
}

fn floats(bytes: &[u8]) -> impl Iterator<Item = f64> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&b| f64::from(f32::from_ne_bytes(b)))
}

fn differences(
    name: &str,
    width: u32,
    actual: &[u8],
    expected: &[u8],
    tolerance: impl Fn(f64) -> f64,
) -> (usize, f64) {
    let mut bad = 0;
    let mut worst = 0.;
    for (i, (value, apple)) in floats(actual).zip(floats(expected)).enumerate() {
        let tol = tolerance(apple);
        let error = (value - apple).abs();
        if error / tol > worst {
            worst = error / tol;
        }
        if error <= tol {
            continue;
        }
        if bad < 3 {
            let pixel = i / 4;
            println!(
                "  {name} pixel ({},{}).{}: V3D {value}, Apple {apple}",
                pixel % width as usize,
                pixel / width as usize,
                i % 4
            );
        }
        bad += 1;
    }
    (bad, worst)
}

pub(super) fn run(run: &mut Run, directory: &CStr) {
    swizzle::run(
        run,
        Section {
            directory,
            folder: "swz",
        },
    );
    types::run(
        run,
        Section {
            directory,
            folder: "tt",
        },
    );
}
