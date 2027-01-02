//! k_copy, k_sample and k_csample, including measured interleaved 4:2:2
//! and 10-bit two-plane 4:2:0 behavior for VideoToolbox and HDRProcessing.
use super::super::mfcs::half;
use super::{Binding, Bindings, Compute, Random, Run, message, texture::Image};
use crate::texture::Sampler;
use core::mem::offset_of;
use pectin_graphics_layout::image::decode_half;

fn bindings(src: &Image, dst: &Image) -> Bindings {
    let mut bindings = Bindings::empty();
    bindings.set_texture(1, src.binding());
    bindings.set_texture(0, dst.binding());
    bindings
}

fn copy(run: &mut Run, pipeline: &Compute, src: &Image, dst: &Image, name: &str) -> bool {
    let bindings = bindings(src, dst);
    // SAFETY: The two textures have disjoint live mappings. The compiler
    // retiles both 32x32 threadgroups into 32x8 hardware groups.
    unsafe { pipeline.run(run, name, &bindings, [2, 1], [32, 32], None) }
}

fn round_trip(run: &mut Run, air: &[u8], random: &mut Random) {
    let Some(pipeline) = Compute::make(run, (c"k_copy", air)) else {
        return;
    };
    check!(
        run,
        pipeline.max_threads() == 1024,
        "k_copy should be re-tileable"
    );
    let mut src = Image::new(run, 37, 23, 80);
    let mid = Image::new(run, 37, 23, 115);
    let dst = Image::new(run, 37, 23, 70);
    src.randomize(random);
    let first = copy(run, &pipeline, &src, &mid, "k_copy bgra8->rgba16f");
    let second = copy(run, &pipeline, &mid, &dst, "k_copy rgba16f->rgba8");
    if first && second && run.hardware {
        let (mut bad16, mut bad8) = (0, 0);
        for y in 0..src.height {
            for x in 0..src.width {
                let source = src.texel(x, y);
                let intermediate = mid.texel(x, y);
                let result = dst.texel(x, y);
                for c in 0..4 {
                    bad16 +=
                        usize::from((intermediate[c] - decode_half(half(source[c]))).abs() > 1e-3);
                    bad8 += usize::from((result[c] - source[c]).abs() > 0.5 / 255.);
                }
            }
        }
        let channels = src.width * src.height * 4;
        check!(
            run,
            bad16 == 0,
            "k_copy bgra8->rgba16f: {bad16} of {channels} channels wrong"
        );
        check!(
            run,
            bad8 == 0,
            "k_copy rgba16f->rgba8 round trip: {bad8} of {channels} channels wrong"
        );
        let pad = dst
            .bytes()
            .chunks_exact(dst.pitch as usize)
            .flat_map(|row| &row[dst.width as usize * 4..])
            .filter(|&&b| b != 0)
            .count();
        check!(
            run,
            pad == 0,
            "k_copy wrote {pad} bytes outside the texture rows"
        );
        run.passed += i32::from(bad16 == 0 && bad8 == 0 && pad == 0);
    }
    src.retain();
    mid.retain();
    dst.retain();
}

// Params in mfcs_kernels.metal. Only scale and origin are read. Zero the
// trailing size words which were left unspecified by the original caller.
#[repr(C)]
struct Params {
    scale: [f32; 4],
    origin: [f32; 2],
    size: [u32; 2],
}
const _: () = {
    assert!(
        size_of::<Params>() == 32
            && offset_of!(Params, origin) == 16
            && offset_of!(Params, size) == 24
    );
};

fn difference(
    dst: &Image,
    tolerance: f32,
    mut reference: impl FnMut(u32, u32) -> [f32; 4],
) -> (usize, f32) {
    let (mut bad, mut worst) = (0, 0.);
    for y in 0..dst.height {
        for x in 0..dst.width {
            for (expected, got) in reference(x, y).into_iter().zip(dst.texel(x, y)) {
                let error = (expected - got).abs();
                if error > worst {
                    worst = error;
                }
                bad += usize::from(error > tolerance);
            }
        }
    }
    (bad, worst)
}

fn sampled(run: &mut Run, pipeline: &Compute, src: &Image, dst: &Image) {
    let subsampled = matches!(src.format, 240 | 241 | 543);
    for mode in 0..2 {
        let repeat = mode == 1;
        let linear = !repeat;
        let scale = if repeat {
            [0.07, 0.09, 0.013, 0.02]
        } else if subsampled {
            [1.7, 1.3, 0.25, -0.4]
        } else {
            [0.8, 0.7, 0.25, -0.4]
        };
        let origin = if repeat { [-0.3, 0.1] } else { [-2., -1.5] };
        let params = Params {
            scale,
            origin,
            size: [0; 2],
        };
        let mut bindings = bindings(src, dst);
        bindings.set_buffer(
            0,
            Binding::upload((&raw const params).cast(), size_of::<Params>() as u32),
        );
        let address = if repeat { 2 } else { 4 };
        bindings.set_sampler(
            0,
            Sampler::fixture(linear, linear, [address, address, 0], repeat),
        );
        let filter = if repeat {
            "nearest/repeat"
        } else {
            "linear/zero"
        };
        let name = if subsampled {
            format!("k_sample pf {} {filter}", src.format)
        } else {
            let coords = if repeat { "normalized" } else { "pixel" };
            format!("k_sample {filter}/{coords}")
        };
        // SAFETY: Both textures and the complete 32-byte upload stay
        // live and stationary for this synchronous dispatch.
        let ok = unsafe { pipeline.run(run, &name, &bindings, [3, 3], [8, 8], None) };
        if ok && run.hardware {
            let (bad, worst) = difference(dst, 2. / 255., |x, y| {
                let mut u = origin[0] + x as f32 * scale[0] + scale[2];
                let mut v = origin[1] + y as f32 * scale[1] + scale[3];
                if repeat {
                    u *= src.width as f32;
                    v *= src.height as f32;
                }
                src.sample(u, v, linear, repeat)
            });
            if subsampled {
                check!(
                    run,
                    bad == 0,
                    "{name}: {bad} of {} channels wrong",
                    dst.width * dst.height * 4
                );
            } else {
                check!(
                    run,
                    bad == 0,
                    "k_sample mode {mode}: {bad} channels off by > 2/255 (worst {worst:.4})"
                );
                println!(
                    "  k_sample mode {mode}: worst difference to the CPU reference {worst:.5}"
                );
            }
            run.passed += i32::from(bad == 0);
        }
    }
}

pub(super) fn textures(run: &mut Run, air: &[u8], random: &mut Random) {
    round_trip(run, air, random);
    if let Some(pipeline) = Compute::make(run, (c"k_sample", air)) {
        let mut src = Image::new(run, 16, 12, 70);
        let dst = Image::new(run, 24, 20, 115);
        src.randomize(random);
        sampled(run, &pipeline, &src, &dst);
        src.retain();
        dst.retain();
    }
    if let Some(pipeline) = Compute::make(run, (c"k_csample", air)) {
        let mut src = Image::new(run, 13, 9, 80);
        let dst = Image::new(run, 20, 14, 70);
        src.randomize(random);
        let bindings = bindings(&src, &dst);
        // SAFETY: The constexpr sampler uses only these two live mappings.
        let ok = unsafe { pipeline.run(run, "k_csample", &bindings, [1, 1], [20, 14], None) };
        if ok && run.hardware {
            let (bad, worst) = difference(&dst, 2. / 255., |x, y| {
                src.sample(x as f32 * 0.75 + 0.3, y as f32 * 0.75 + 0.3, true, false)
            });
            check!(
                run,
                bad == 0,
                "k_csample: {bad} channels off by > 2/255 (worst {worst:.4})"
            );
            run.passed += i32::from(bad == 0);
        }
        src.retain();
        dst.retain();
    }
}

pub(super) fn subsampled(run: &mut Run, air: &[u8], random: &mut Random) {
    let copy_pipeline = Compute::make(run, (c"k_copy", air));
    let sample_pipeline = Compute::make(run, (c"k_sample", air));
    if let (Some(cp), Some(sp)) = (&copy_pipeline, &sample_pipeline) {
        for format in [240, 241, 543] {
            let mut src = Image::new(run, 38, 22, format);
            let dst = Image::new(run, 38, 22, 115);
            let sampled_dst = Image::new(run, 24, 20, 115);
            src.randomize(random);
            let name = format!("k_copy pf {format} -> rgba16f");
            if copy(run, cp, &src, &dst, &name) && run.hardware {
                let (bad, _) = difference(&dst, 1. / 255., |x, y| src.texel(x, y));
                check!(
                    run,
                    bad == 0,
                    "{name}: {bad} of {} channels wrong",
                    src.width * src.height * 4
                );
                run.passed += i32::from(bad == 0);
            }
            sampled(run, sp, &src, &sampled_dst);

            let reversed = bindings(&dst, &src);
            let mut error = [0; 512];
            // SAFETY: Both mappings remain live through the refused write.
            let written =
                unsafe { cp.dispatch(&reversed, [2, 1, 1], [32, 32, 1], None, &mut error) };
            check!(
                run,
                !written && message(&error).contains("cannot be written"),
                "k_copy into pf {format}: expected a refusal, got {} ({})",
                i32::from(written),
                message(&error)
            );
            src.retain();
            dst.retain();
            sampled_dst.retain();
        }
    }
    drop(copy_pipeline);
    drop(sample_pipeline);
}
