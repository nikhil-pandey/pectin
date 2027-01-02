//! VideoToolbox's 320x180 yuvs to 420v capture from vt_capture.m.
//! The two output planes use R32Uint views of four luma bytes or two
//! interleaved CbCr pairs per texel.
use super::{Binding, Bindings, CStr, Compute, Run, path, read, texture::Image};
use crate::texture::Sampler;

pub(super) fn run(run: &mut Run, dir: &CStr) {
    let mut data = Vec::new();
    for file in [
        "vt_VTMTSComputeFunction_spec.bc",
        "vt_buf0.bin",
        "vt_buf1.bin",
        "vt_buf2.bin",
        "vt_buf3.bin",
        "vt_src.bin",
        "vt_dst0.bin",
        "vt_dst1.bin",
    ] {
        let filename = path::<1024>(dir, &[b"vt/", file.as_bytes()].concat());
        let Some(bytes) = read(&filename) else {
            println!(
                "  (skipping VideoToolbox transfer: no {})",
                filename.to_string_lossy()
            );
            return;
        };
        data.push(bytes);
    }
    const WIDTH: u32 = 320;
    const HEIGHT: u32 = 180;
    let pixels = (WIDTH * HEIGHT) as usize;
    if data[5].len() != pixels * 2 || data[6].len() != pixels || data[7].len() != pixels / 2 {
        check!(
            run,
            false,
            "VideoToolbox vectors have unexpected sizes ({} {} {})",
            data[5].len(),
            data[6].len(),
            data[7].len()
        );
        return;
    }
    let Some(pipeline) = Compute::make(run, (c"VTMTSComputeFunction", &data[0])) else {
        return;
    };
    let mut source = Image::new(run, WIDTH, HEIGHT, 240);
    let luma = Image::new(run, WIDTH / 4, HEIGHT, 53);
    let chroma = Image::new(run, WIDTH / 4, HEIGHT / 2, 53);
    for (y, row) in data[5]
        .as_chunks::<{ WIDTH as usize * 2 }>()
        .0
        .iter()
        .enumerate()
    {
        source.write_row(y, row);
    }

    let mut bindings = Bindings::empty();
    for (i, upload) in data[1..=4].iter().enumerate() {
        bindings.set_buffer(
            i,
            Binding::upload(upload.as_ptr().cast(), upload.len() as u32),
        );
    }
    bindings.set_texture(0, source.binding());
    bindings.set_texture(1, luma.binding());
    bindings.set_texture(2, chroma.binding());
    bindings.set_sampler(0, Sampler::fixture(true, true, [0; 3], true));
    // SAFETY: All four captured upload buffers and three BOs are held
    // unchanged until the 3x3 dispatch completes.
    let ok = unsafe {
        pipeline.run(
            run,
            "VTMTSComputeFunction yuvs->420v 320x180",
            &bindings,
            [3, 3],
            [32, 32],
            None,
        )
    };
    if ok && run.hardware {
        let (mut bad, mut worst) = (0, 0);
        for (plane, label, reference) in [(&luma, "Y'", &data[6]), (&chroma, "CbCr", &data[7])] {
            for (y, (row, expected)) in plane
                .bytes()
                .chunks_exact(plane.pitch as usize)
                .zip(reference.as_chunks::<{ WIDTH as usize }>().0.iter())
                .enumerate()
            {
                for (x, (&got, &apple)) in row.iter().zip(expected).enumerate() {
                    let difference = got.abs_diff(apple);
                    worst = worst.max(difference);
                    if difference > 1 {
                        if bad < 6 {
                            println!("  VT {label} ({x},{y}): {got}, Apple {apple}");
                        }
                        bad += 1;
                    }
                }
            }
        }
        check!(
            run,
            bad == 0,
            "VTMTSComputeFunction yuvs->420v: {bad} bytes differ from Apple's by more than 1 (worst {worst})"
        );
        run.passed += i32::from(bad == 0);
    }
    source.retain();
    luma.retain();
    chroma.retain();
}
