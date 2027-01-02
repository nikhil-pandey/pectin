//! Replay the linked-function refusal and exact results, then the quad
//! lane order and both shuffle directions for compute and tile kernels.
use super::{Run, compute::Compute, message, path, read};
use crate::compiler_ffi::Bindings;
use crate::pass::Texture;
use core::ffi::CStr;
use std::ffi::CString;

pub(super) fn functions(run: &mut Run, directory: &CStr) {
    let filename = path::<1200>(directory, b"lnk/lnk_k.bc");
    let Some(kernel) = read(&filename) else {
        println!(
            "  (skipping linked functions: no {})",
            filename.to_string_lossy()
        );
        return;
    };
    let f = read(&path::<1200>(directory, b"lnk/lnk_f.bc"));
    let g = read(&path::<1200>(directory, b"lnk/lnk_g.bc"));
    let data = read(&path::<1200>(directory, b"lnk/lnk.in"));
    let reference = read(&path::<1200>(directory, b"lnk/lnk.ref"));
    let vectors = data
        .zip(reference)
        .filter(|(input, expected)| input.len() == 1024 && expected.len() == 1024);
    check!(
        run,
        f.is_some() && g.is_some() && vectors.is_some(),
        "lnk: incomplete capture"
    );

    let mut error = [0; 512];
    let missing = Compute::create(c"lnk_k", &kernel, &mut error);
    check!(
        run,
        missing.is_none() && message(&error).contains("lnk_f"),
        "lnk_k without its linked functions refused, naming lnk_f ({})",
        if missing.is_some() {
            "made".into()
        } else {
            message(&error)
        }
    );
    drop(missing);
    let pipeline = f.as_deref().zip(g.as_deref()).and_then(|(f, g)| {
        Compute::linked(
            c"lnk_k",
            &kernel,
            [(c"lnk_f", f), (c"lnk_g", g)],
            &mut error,
        )
    });
    check!(
        run,
        pipeline.is_some(),
        "lnk_k with lnk_f and lnk_g linked: {}",
        message(&error)
    );
    let (mut ran, mut same) = (0, 0);
    if let (Some(pipeline), Some((input, expected))) = (&pipeline, vectors) {
        let mut source = run.buffer(1024, c"lnk_in").expect("linked input");
        let mut output = run.buffer(1024, c"lnk_out").expect("linked output");
        source.write(&input);
        output.fill(0xff);
        let mut bindings = Bindings::empty();
        bindings.set_buffer(0, source.binding(0, 1024));
        bindings.set_buffer(1, output.binding(0, 1024));
        // SAFETY: The two mapped 256-element buffers remain idle until the
        // synchronous linked kernel completes its four workgroups.
        let ok = unsafe {
            pipeline.dispatch(
                &bindings,
                [4, 1, 1],
                [64, 1, 1],
                Some([256, 1, 1]),
                &mut error,
            )
        };
        check!(run, ok, "lnk_k: {}", message(&error));
        if ok {
            ran = 1;
            if run.hardware {
                // SAFETY: The whole output was initialized and the GPU has finished.
                let got = unsafe { output.bytes() };
                let mut bad = 0;
                for (i, (&v3d, &apple)) in got
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(expected.as_chunks::<4>().0)
                    .enumerate()
                {
                    if v3d != apple {
                        if bad < 3 {
                            println!(
                                "  lnk o[{i}]: V3D {}, Apple {}",
                                f32::from_ne_bytes(v3d),
                                f32::from_ne_bytes(apple)
                            );
                        }
                        bad += 1;
                    }
                }
                println!("  lnk: {bad} of 256 values differ");
                check!(run, bad == 0, "lnk_k: differs from this Mac's GPU");
                if bad == 0 {
                    same = 1;
                    run.passed += 1;
                }
            }
        }
        drop(source);
        drop(output);
    }
    drop(pipeline);
    let suffix = if run.hardware {
        ""
    } else {
        " (its output is compared with --hw)"
    };
    println!("  linked functions: {ran} of 1 case run{suffix}");
    if run.hardware {
        println!("  linked functions: {same} of 1 match this Mac's GPU");
    }
}

fn lane(bytes: &[u8; 16]) -> String {
    let [xy, q, x, y] = bytes
        .as_chunks::<4>()
        .0
        .first_chunk::<4>()
        .unwrap()
        .map(u32::from_ne_bytes);
    format!(
        "({},{}) q{q} ^1 ({},{}) ^2 ({},{})",
        xy & 255,
        xy >> 8,
        x & 255,
        x >> 8,
        y & 255,
        y >> 8
    )
}

pub(super) fn quad_map(run: &mut Run, directory: &CStr) {
    let (mut ran, mut same) = (0, 0);
    for kind in ['k', 't', 'h'] {
        let filename = path::<1200>(directory, format!("qmap/qmap_{kind}.bc").as_bytes());
        let Some(code) = read(&filename) else {
            println!("  (skipping quad map: no {})", filename.to_string_lossy());
            return;
        };
        let name = CString::new(format!("qmap_{kind}")).unwrap();
        let Some(pipeline) = Compute::make(run, (&name, &code)) else {
            continue;
        };
        drop(code);
        for side in [4, 8, 16] {
            let size = side * side * 16;
            let mut output = run.buffer(size, c"qmap_out").expect("quad map output");
            let mut attachment = run.buffer(32 * 32 * 8, c"qmap_att").expect("quad map tile");
            output.fill(0xff);
            attachment.fill(0);
            let mut bindings = Bindings::empty();
            bindings.set_buffer(0, output.binding(0, size));
            if kind != 'k' {
                let (handle, va) = attachment.address();
                bindings.set_texture(
                    15,
                    Texture {
                        handle,
                        va,
                        width: 32,
                        height: 32,
                        pitch: 256,
                        pixel_format: 115,
                        ..Texture::default()
                    },
                );
                bindings.imageblock(32, 32);
            }
            let label = format!("qmap_{kind} {side}x{side}");
            let mut error = [0; 512];
            // SAFETY: The single workgroup has a complete output and
            // both tile variants retain the same 32 by 32 attachment.
            let ok =
                unsafe { pipeline.dispatch(&bindings, [1; 3], [side, side, 1], None, &mut error) };
            check!(run, ok, "{label}: {}", message(&error));
            if ok {
                ran += 1;
            }
            if ok && run.hardware {
                let input = format!("qmap/qmap_{kind}_{side}x{side}.ref");
                let expected = read(&path::<1200>(directory, input.as_bytes()))
                    .filter(|b| b.len() == size as usize);
                let mut bad = 0;
                if let Some(expected) = &expected {
                    // SAFETY: All bytes were initialized and the dispatch
                    // completed before the capture was opened.
                    let got = unsafe { output.bytes() };
                    for (i, (v3d, apple)) in got
                        .as_chunks::<16>()
                        .0
                        .iter()
                        .zip(expected.as_chunks::<16>().0)
                        .enumerate()
                    {
                        if v3d != apple {
                            if bad < 4 {
                                println!(
                                    "  {label} thread {i}: V3D {}, Apple {}",
                                    lane(v3d),
                                    lane(apple)
                                );
                            }
                            bad += 1;
                        }
                    }
                }
                let exact = expected.is_some() && bad == 0;
                check!(run, exact, "{label}: {bad} threads differ from Apple's GPU");
                if exact {
                    same += 1;
                    run.passed += 1;
                }
            }
            drop(output);
            drop(attachment);
        }
    }
    let suffix = if run.hardware {
        ""
    } else {
        " (compared with --hw)"
    };
    println!("  quad map: {ran} of 9 cases run{suffix}");
    if run.hardware {
        println!("  quad map: {same} of 9 match this Mac's GPU");
    }
}
