//! Four-sample render passes, resolve, kernel and fragment reads from
//! ms_capture. Keep both store actions and the independent refusal cases.
use super::super::{Error, compute::Compute, device::Buffer};
use super::*;
use crate::compiler_ffi::Bindings;
use crate::pass::Texture;
use crate::render::Color;
use core::ffi::c_char;
use std::ffi::CString;

mod compare;

struct Case {
    function: CString,
    format: u32,
    width: u32,
    height: u32,
    blend: u32,
    coverage: u32,
    depth: u32,
    split: u32,
    count: u32,
    bpp: u32,
    vertices: Vec<u8>,
    resolved: Vec<u8>,
    references: Option<(Vec<u8>, Vec<u8>)>,
    fragment: Vec<u8>,
}

struct Images {
    multisample: Buffer,
    resolve: Buffer,
    vertices: Buffer,
    samples: Buffer,
    weighted: Buffer,
    pitch: u32,
    resolve_pitch: u32,
}

impl Images {
    fn new(run: &Run, case: &Case) -> Self {
        let (w, h) = (case.width, case.height);
        let pitch = (2 * w * case.bpp).next_multiple_of(64);
        let resolve_pitch = (w * case.bpp).next_multiple_of(64);
        let mut multisample = run.buffer(pitch * 2 * h, c"ms_tex").expect("4x target");
        let mut resolve = run
            .buffer(resolve_pitch * h, c"ms_res")
            .expect("resolve target");
        let mut vertices = run
            .buffer(case.vertices.len().next_multiple_of(256) as u32, c"ms_vtx")
            .expect("4x vertices");
        let mut samples = run.buffer(w * h * 64, c"ms_out").expect("4x sample reads");
        let mut weighted = run.buffer(w * h * 16, c"ms_rd").expect("4x weighted sum");
        multisample.fill(0);
        resolve.fill(0);
        samples.fill(0);
        weighted.fill(0);
        vertices.write_at(0, &case.vertices);
        Self {
            multisample,
            resolve,
            vertices,
            samples,
            weighted,
            pitch,
            resolve_pitch,
        }
    }

    fn texture(&self, case: &Case) -> Texture {
        let (handle, va) = self.multisample.address();
        Texture {
            handle,
            va,
            width: case.width,
            height: case.height,
            pitch: self.pitch,
            pixel_format: case.format,
            kind: 6,
            ..Texture::default()
        } // MFCS_TEX_2D_MS in mfcs_pass.h.
    }
}

impl Case {
    fn read(section: &Section<'_>, raw: &[u8]) -> Option<Self> {
        let data = section.description(raw);
        let mut function = [0u8; 64];
        let [
            mut format,
            mut width,
            mut height,
            mut blend,
            mut coverage,
            mut depth,
            mut store,
            mut split,
            mut count,
        ] = [0u32; 9];
        // SAFETY: Input is terminated. %63s has 64 bytes and the nine
        // %u values have separate unsigned int destinations.
        let fields = unsafe {
            sscanf(
                data.as_ptr().cast(),
                c"%63s %u %u %u %u %u %u %u %u %u".as_ptr(),
                function.as_mut_ptr().cast::<c_char>(),
                &raw mut format,
                &raw mut width,
                &raw mut height,
                &raw mut blend,
                &raw mut coverage,
                &raw mut depth,
                &raw mut store,
                &raw mut split,
                &raw mut count,
            )
        };
        let function = CStr::from_bytes_until_nul(&function).unwrap().to_owned();
        let bpp = match format {
            125 => 16,
            115 => 8,
            _ => 4,
        };
        let pixels = width as usize * height as usize;
        let vertices = section.file(raw, b".vtx");
        let resolved = section.file(raw, b".res");
        let stored = (store == 3).then(|| (section.file(raw, b".ms"), section.file(raw, b".rd")));
        let fragment = section.file(function.to_bytes(), b".bc");
        if fields != 10 || width == 0 || height == 0 || count == 0 {
            return None;
        }
        let references = if let Some((samples, weighted)) = stored {
            Some((
                samples.filter(|v| v.len() == pixels * 64)?,
                weighted.filter(|v| v.len() == pixels * 16)?,
            ))
        } else {
            None
        };
        Some(Self {
            function,
            format,
            width,
            height,
            blend,
            coverage,
            depth,
            split,
            count,
            bpp,
            vertices: vertices.filter(|v| v.len() == count as usize * 32)?,
            resolved: resolved.filter(|v| v.len() == pixels * bpp as usize)?,
            references,
            fragment: fragment?,
        })
    }

    fn passes(
        &self,
        run: &mut Run,
        name: &str,
        images: &Images,
        pipeline: &render::Pipeline,
        error: &mut Error,
    ) -> bool {
        let (width, height) = (self.width, self.height);
        let count = if self.split != 0 { 2 } else { 1 };
        for i in 0..count {
            let last = i + 1 == count;
            let mut pass = Pass::capture(width, height);
            pass.samples(4);
            pass.color_target(
                0,
                self.format,
                images.multisample.address(),
                images.pitch,
                if i == 0 { 2 } else { 1 },
                u8::from(!last || self.references.is_some()),
            );
            pass.clear_color(0, [0.1, 0.2, 0.3, 1.]);
            // V3D cannot average RGBA32Float, so the interpolation
            // cases compare the individual samples without a resolve.
            if last && self.format != 125 {
                pass.resolve(images.resolve.address(), images.resolve_pitch);
            }
            if self.depth != 0 {
                pass.clear_depth(252, 1.);
            }
            let first = if i == 0 { 0 } else { self.split * 3 };
            let vertices = if last {
                self.count.wrapping_sub(first)
            } else {
                self.split * 3
            };
            let mut draw = DrawState::new(pipeline.raw(), width, height, 3, vertices);
            draw.vertices(first, vertices);
            draw.vertex_buffer(0, images.vertices.binding(0, self.vertices.len() as u32), 0);
            draw.depth(if self.depth != 0 { 1 } else { 7 }, self.depth as u8);
            // SAFETY: All targets, the vertex upload and the pipeline
            // remain live and unborrowed through each complete pass.
            let result =
                unsafe { render::encode(&pass, error, |pass, error| draw.submit(pass, error)) };
            check!(
                run,
                result.is_some(),
                "{name}: pass {i}: {}",
                message(error)
            );
            if result.is_none() {
                return false;
            }
        }
        true
    }

    fn readback(
        &self,
        run: &mut Run,
        name: &str,
        images: &Images,
        readers: &Readers,
        error: &mut Error,
    ) -> bool {
        if self.references.is_none() {
            return true;
        }
        let (width, height) = (self.width, self.height);
        if let Some(kernel) = &readers.kernel {
            let mut bindings = Bindings::empty();
            bindings.set_texture(0, images.texture(self));
            bindings.set_buffer(0, images.samples.binding(0, width * height * 64));
            // SAFETY: Separate output and 4x mappings stay live and idle
            // during the synchronous kernel dispatch.
            let ok = unsafe {
                kernel.run(
                    run,
                    name,
                    &bindings,
                    [width.div_ceil(8), height.div_ceil(8)],
                    [8, 8],
                    Some([width, height, 1]),
                )
            };
            if !ok {
                return false;
            }
        }
        if let Some(fragment) = &readers.fragment {
            let mut draw = DrawState::new(fragment.raw(), width, height, 3, 3);
            draw.texture(0, images.texture(self));
            let mut pass = Pass::capture(width, height);
            pass.color_target(0, 125, images.weighted.address(), width * 16, 2, 1);
            // SAFETY: The fragment pipeline reads the same live 4x BO
            // while writing to its own RGBA32Float output.
            let result =
                unsafe { render::encode(&pass, error, |pass, error| draw.submit(pass, error)) };
            check!(
                run,
                result.is_some(),
                "{name}: ms_fs_read: {}",
                message(error)
            );
            if result.is_none() {
                return false;
            }
        }
        true
    }

    fn execute(
        &self,
        run: &mut Run,
        raw: &[u8],
        vs: &[u8],
        readers: &Readers,
        totals: &mut Totals,
        error: &mut Error,
    ) {
        let name = String::from_utf8_lossy(raw);
        let mut desc = Descriptor::target_fixture(vs, c"ms_vs", &self.function, self.format, None);
        desc.split_fragment(&self.fragment);
        desc.state.multisample(4, self.coverage as u8);
        desc.state.color[0] = Color::capture(self.format, [self.blend as u8, 4, 5, 0, 4, 5, 0], 15);
        if self.depth != 0 {
            desc.state.depth_stencil(252, 0);
        }
        // SAFETY: The AIR stages and names remain live during creation.
        let pipeline = unsafe { render::Pipeline::create(&desc, error) };
        check!(run, pipeline.is_some(), "{name}: {}", message(error));
        let images = Images::new(run, self);
        if let Some(pipeline) = pipeline {
            if self.passes(run, &name, &images, &pipeline, error)
                && self.readback(run, &name, &images, readers, error)
            {
                totals.ran += 1;
                if run.hardware {
                    let ok = self.compare(run, raw, &images);
                    totals.matched(run, usize::from(!ok));
                }
            }
            drop(pipeline);
        }
        drop(images);
    }
}

struct Readers {
    fragment: Option<render::Pipeline>,
    kernel: Option<Compute>,
}

fn refusals(
    run: &mut Run,
    section: &Section<'_>,
    vertex: &[u8],
    readers: &Readers,
    error: &mut Error,
) -> usize {
    let code = section.file(b"ms_fs", b".bc");
    let create = |count, error: &mut Error| {
        let mut desc = Descriptor::target_fixture(vertex, c"ms_vs", c"ms_fs", 70, None);
        desc.split_fragment(code.as_deref()?);
        desc.state.multisample(count, 0);
        // SAFETY: The modules and names outlive the creation request.
        unsafe { render::Pipeline::create(&desc, error) }
    };
    let two = create(2, error);
    check!(
        run,
        code.is_some() && two.is_none() && message(error).contains("1 or 4"),
        "2 samples per pixel not refused ({})",
        message(error)
    );
    let mut refused = usize::from(code.is_some() && two.is_none());
    drop(two);
    let four = create(4, error);
    check!(run, four.is_some(), "ms_fs 4x: {}", message(error));
    let image = run.buffer(128 * 32, c"ms_1x").expect("refusal target");
    let (handle, va) = image.address();
    let mut pass = Pass::color_fixture(handle, va, 70, 16, 64, 0);
    if let Some(pipeline) = &four {
        let draw = DrawState::new(pipeline.raw(), 16, 16, 3, 3);
        // SAFETY: The pass borrows the live BO and the mismatched draw
        // retains the pipeline. Always abort this probe after drawing.
        unsafe {
            render::encode(&pass, error, |pass, error| {
                let drew = draw.submit(pass, error);
                check!(
                    run,
                    !drew && message(error).contains("per pixel"),
                    "4x pipeline in a 1x pass not refused ({})",
                    message(error)
                );
                refused += usize::from(!drew);
                false
            })
        };
    }
    pass.samples(4);
    pass.color_target(0, 70, (handle, va), 128, 2, 1);
    pass.resolve((0, 0), 0);
    // SAFETY: The color target remains live. A missing resolve attachment
    // is rejected at begin, with no submission even on unexpected success.
    let rejected = unsafe { render::refused(&pass, error) };
    check!(
        run,
        rejected && message(error).contains("without a resolve texture"),
        "resolve without a resolve texture not refused ({})",
        message(error)
    );
    refused += usize::from(rejected);
    pass.color_target(0, 53, (handle, va), 128, 2, 1);
    pass.resolve((handle, va), 64);
    // SAFETY: The same live allocation backs both integer views. No
    // drawing occurs in this begin-only rejection probe.
    let rejected = unsafe { render::refused(&pass, error) };
    check!(
        run,
        rejected && message(error).contains("cannot be resolved"),
        "resolve of R32Uint not refused ({})",
        message(error)
    );
    refused += usize::from(rejected);

    let mut bindings = Bindings::empty();
    bindings.set_texture(
        0,
        Texture {
            handle,
            va,
            width: 16,
            height: 16,
            pitch: 64,
            pixel_format: 70,
            ..Texture::default()
        },
    );
    bindings.set_buffer(0, image.binding(0, 64 * 16));
    let ran = readers.kernel.as_ref().is_none_or(|kernel| {
        // SAFETY: The single allocation covers the two bound ranges.
        // The kernel expects a multisample texture and refuses this view.
        unsafe { kernel.dispatch(&bindings, [2, 2, 1], [8, 8, 1], Some([16, 16, 1]), error) }
    });
    check!(
        run,
        !ran && message(error).contains("2D multisample"),
        "2D texture for texture2d_ms not refused ({})",
        message(error)
    );
    refused += usize::from(!ran);
    drop(image);
    drop(four);
    refused
}

pub(super) fn run(run: &mut Run, section: Section<'_>) {
    let Some(list) = section.list("multisampling") else {
        return;
    };
    let [Some(vertex), Some(full), Some(fragment), Some(kernel)] =
        [b"ms_vs".as_slice(), b"ms_full", b"ms_fs_read", b"ms_read_k"]
            .map(|name| section.file(name, b".bc"))
    else {
        check!(
            run,
            false,
            "ms: missing ms_vs / ms_full / ms_fs_read / ms_read_k AIR"
        );
        return;
    };
    let mut error = [0; 512];
    let kernel = Compute::make(run, (c"ms_read_k", &kernel));
    let mut desc = Descriptor::target_fixture(&full, c"ms_full", c"ms_fs_read", 125, None);
    desc.split_fragment(&fragment);
    // SAFETY: The captured bitcode and names outlive pipeline creation.
    let fragment = unsafe { render::Pipeline::create(&desc, &mut error) };
    check!(run, fragment.is_some(), "ms_fs_read: {}", message(&error));
    let readers = Readers { fragment, kernel };
    let mut totals = Totals::default();
    for raw in lines(&list) {
        totals.cases += 1;
        let Some(case) = Case::read(&section, raw) else {
            check!(
                run,
                false,
                "{}: incomplete case",
                String::from_utf8_lossy(raw)
            );
            continue;
        };
        case.execute(run, raw, &vertex, &readers, &mut totals, &mut error);
    }
    let refused = refusals(run, &section, &vertex, &readers, &mut error);
    drop(readers);
    let Totals { cases, ran, same } = totals;
    let suffix = if run.hardware {
        ""
    } else {
        " (their output is compared with --hw)"
    };
    println!("  multisampling: {ran} of {cases} 4x cases run, {refused} of 5 refusals{suffix}");
    if run.hardware {
        let suffix = if same == ran && ran == cases {
            ": all"
        } else {
            ""
        };
        println!("  multisampling: {same} of {ran} match Apple's GPU{suffix}");
    }
}
