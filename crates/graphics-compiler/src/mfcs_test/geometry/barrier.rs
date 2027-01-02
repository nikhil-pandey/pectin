//! bar_capture.m defines the expected inverse of a gradient. Apple GPUs
//! do not have the render-pass barriers under test here.
use super::*;
use crate::pass::Texture;
use crate::render::Color;
use core::ffi::{c_int, c_void};

type Ptr = *mut c_void;

// SAFETY: Only the active pass owner calls these native operations. The
// counter is part of the native pass and is inspected between draws.
unsafe extern "C" {
    fn mfrp_pass_barrier(pass: Ptr, error: *mut u8, size: usize) -> c_int;
    fn mfrp_debug_pass_barriers(pass: Ptr) -> u32;
}

pub(super) fn run(run: &mut Run, section: Section<'_>) {
    let label = "render pass barriers";
    let Some(list) = section.list(label) else {
        return;
    };
    let vertex = section.file(b"bar_vs", b".bc");
    let first = section.file(b"bar_fs0", b".bc");
    let second = section.file(b"bar_fs1", b".bc");
    let mut totals = Totals::default();
    if let (Some(vs), Some(fs0), Some(fs1)) = (vertex, first, second) {
        for raw in lines(&list) {
            totals.cases += 1;
            let name = format!("bar {}", String::from_utf8_lossy(raw));
            let data = section.description(raw);
            let [mut width, mut height, mut kind, mut depth] = [0u32; 4];
            // SAFETY: data ends in NUL. The four %u slots are separate
            // u32s, including the capture's otherwise unused kind field.
            let fields = unsafe {
                sscanf(
                    data.as_ptr().cast(),
                    c"%u %u %u %u".as_ptr(),
                    &raw mut width,
                    &raw mut height,
                    &raw mut kind,
                    &raw mut depth,
                )
            };
            let reference = section.file(raw, b".out");
            let Some(reference) = reference.filter(|pixels| {
                fields == 4
                    && width != 0
                    && height != 0
                    && pixels.len() == width as usize * height as usize * 4
            }) else {
                check!(run, false, "{name}: incomplete case");
                continue;
            };
            let depth = depth != 0;
            let mut error = [0; 512];
            let pipelines =
                [(0, c"bar_fs0", &fs0), (1, c"bar_fs1", &fs1)].map(|(k, fragment, code)| {
                    let mut desc = Descriptor::target_fixture(&vs, c"bar_vs", fragment, 70, None);
                    desc.split_fragment(code);
                    desc.state.depth_stencil(if depth { 252 } else { 0 }, 0);
                    for (slot, color) in desc.state.color[..2].iter_mut().enumerate() {
                        *color = Color::capture(70, [0; 7], if slot == k { 15 } else { 0 });
                    }
                    // SAFETY: Each pipeline borrows the two stage modules and
                    // static names during this synchronous creation.
                    let pipeline = unsafe { render::Pipeline::create(&desc, &mut error) };
                    check!(
                        run,
                        pipeline.is_some(),
                        "{name} pipeline {k}: {}",
                        message(&error)
                    );
                    pipeline
                });
            let [Some(first), Some(second)] = &pipelines else {
                continue;
            };
            let pitch = (width * 4).next_multiple_of(64);
            let mut a = run
                .buffer(pitch * height, c"bar_a")
                .expect("barrier source");
            let mut b = run
                .buffer(pitch * height, c"bar_b")
                .expect("barrier result");
            a.fill(0x5a);
            b.fill(0x5a);
            let mut pass = Pass::capture(width, height);
            for (slot, image) in [&a, &b].into_iter().enumerate() {
                pass.color_target(slot, 70, image.address(), pitch, 2, 1);
                pass.clear_color(slot, [0.1, 0.2, 0.3, 1.]);
            }
            if depth {
                pass.clear_depth(252, 1.);
            }
            let mut draw = DrawState::new(first.raw(), width, height, 3, 6);
            draw.depth(if depth { 1 } else { 7 }, depth.into());
            let q0 = [-1., 0.25, 1., 0.];
            let q1 = [-1., 0.5, 0., 0.];
            let q2 = [0., 0.1, 1., 0.];
            draw.upload(true, 0, &q0);
            let (handle, va) = a.address();
            // SAFETY: The open pass and both pipelines retain their
            // allocations. Stack uploads q0 through q2 outlive every
            // synchronous draw and barrier. No CPU mapping is borrowed.
            let result = unsafe {
                render::encode(&pass, &mut error, |pass, error| {
                    if !draw.submit(pass, error)
                        || mfrp_pass_barrier(pass, error.as_mut_ptr(), error.len()) == 0
                    {
                        return false;
                    }
                    let jobs = mfrp_debug_pass_barriers(pass);
                    check!(
                        run,
                        jobs == 1,
                        "{name}: the barrier ended {jobs} jobs (want 1)"
                    );
                    draw.pipeline(second.raw());
                    draw.texture(
                        0,
                        Texture {
                            handle,
                            va,
                            width,
                            height,
                            pitch,
                            pixel_format: 70,
                            ..Texture::default()
                        },
                    );
                    draw.upload(true, 0, if depth { &q1 } else { &q0 });
                    if !draw.submit(pass, error) {
                        return false;
                    }
                    if depth {
                        draw.upload(true, 0, &q2);
                        if !draw.submit(pass, error) {
                            return false;
                        }
                    }
                    // The final barrier has no intervening draw and must
                    // leave the completed job count unchanged.
                    if mfrp_pass_barrier(pass, error.as_mut_ptr(), error.len()) == 0
                        || mfrp_pass_barrier(pass, error.as_mut_ptr(), error.len()) == 0
                    {
                        return false;
                    }
                    let jobs = mfrp_debug_pass_barriers(pass);
                    check!(
                        run,
                        jobs == 2,
                        "{name}: {jobs} jobs ended by barriers (want 2: an empty one ends none)"
                    );
                    true
                })
            };
            check!(run, result.is_some(), "{name}: {}", message(&error));
            totals.ran += usize::from(result.is_some());
            if result.is_some() && run.hardware {
                // SAFETY: All bytes were initialized and the pass has ended.
                let got = unsafe { b.bytes() };
                let bad =
                    rgba_difference(&name, "expected", got, &reference, width, pitch, |_, _| {
                        false
                    });
                println!("  {name}: {bad} of {} pixels differ", width * height);
                check!(run, bad == 0, "{name}: differs from what Metal defines");
                totals.matched(run, bad);
            }
            drop(a);
            drop(b);
            drop(pipelines);
        }
    } else {
        check!(run, false, "bar: no bar_vs.bc / bar_fs0.bc / bar_fs1.bc");
    }
    totals.report(run, label, "Metal's definition");
}
