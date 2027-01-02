//! CoreImage's stitched kernels and MPSImage's integral columns and rows.
use super::{Binding, Bindings, CStr, Compute, Random, Run, path, read, texture::Image};
use crate::texture::Sampler;

pub(super) fn core_image(run: &mut Run, directory: &CStr, random: &mut Random) {
    for (i, kernel) in [
        c"ci_clampRect_premul_srgb_to_linear_unpremul_swizzle_argb",
        c"ci_asgDownH_affine_nearest",
        c"ci_affine_clamp_to_alpha_premul_linear_to_srgb_unpremul_asgDownV_nearest",
    ]
    .into_iter()
    .enumerate()
    {
        let name = kernel.to_str().unwrap();
        let file = path::<1024>(directory, &[kernel.to_bytes(), b".bc"].concat());
        let Some(code) = read(&file) else {
            println!("  (skipping {name}: no {})", file.to_string_lossy());
            continue;
        };
        let Some(pipeline) = Compute::make(run, (kernel, &code)) else {
            continue;
        };
        let mut src = Image::new(run, 60, 44, if i == 0 { 80 } else { 115 });
        let dst = Image::new(run, 60, 44, if i == 2 { 70 } else { 115 });
        src.randomize(random);

        // Destination flip flag, early-out bounds, clamp rectangle and
        // the first two rows of the identity transform, in that order.
        let mut uniforms = [0f32; 64];
        uniforms[3] = 1.;
        uniforms[6..8].fill(1e6);
        uniforms[20..24].copy_from_slice(&[-1e6, -1e6, 2e6, 2e6]);
        uniforms[24] = 1.;
        uniforms[29] = 1.;
        let mut bindings = Bindings::empty();
        bindings.set_buffer(0, Binding::upload(uniforms.as_ptr().cast(), 256));
        bindings.set_texture(0, dst.binding());
        bindings.set_texture(1, src.binding());
        let address = if i == 0 { 4 } else { 0 };
        bindings.set_sampler(
            0,
            Sampler::fixture(i == 0, i == 0, [address, address, 0], false),
        );
        // SAFETY: The full upload and both BOs remain live until return.
        let ok = unsafe { pipeline.run(run, name, &bindings, [2, 2], [32, 32], None) };
        if ok && run.hardware {
            let (mut nonzero, mut hash) = (0, 0u32);
            for row in dst.bytes().chunks_exact(dst.pitch as usize) {
                for &byte in &row[..(dst.width * dst.bpp) as usize] {
                    nonzero += usize::from(byte != 0);
                    hash = hash.wrapping_mul(31).wrapping_add(u32::from(byte));
                }
            }
            println!(
                "  {name}: {nonzero} non-zero bytes of {}, hash {hash:08x}",
                dst.width * dst.height * dst.bpp
            );
        }
        src.retain();
        dst.retain();
    }
}

// Neither dimension is divisible by four, so both kernels hit their remainder paths.
const WIDTH: u32 = 37;
const HEIGHT: u32 = 23;
const KERNELS: [&CStr; 2] = [c"sum_rgba_columns", c"sum_rgba_rows"];

fn compare(image: &Image, reference: &[[f32; 4]], pass: usize, cfg: usize, bad: &mut usize) {
    let name = KERNELS[pass].to_str().unwrap();
    let output = if pass == 0 { "mid" } else { "dst" };
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            if *bad >= 8 {
                return;
            }
            let expected = reference[(y * WIDTH + x) as usize];
            let (u, v) = if pass == 0 { (x + 1, y) } else { (x, y + 1) };
            let got = image.texel(u, v);
            for c in 0..4 {
                if (got[c] - expected[c]).abs() > 1e-3 * (1. + expected[c].abs()) {
                    println!(
                        "  {name} cfg {cfg}: {output}({u},{v}).{c} = {:.6}, expected {:.6}",
                        got[c], expected[c]
                    );
                    *bad += 1;
                    break;
                }
            }
        }
    }
}

fn reference(run: &mut Run, src: &Image, mid: &Image, dst: &Image, linear: bool) {
    let mut expected = vec![[0.; 4]; (WIDTH * HEIGHT) as usize];
    let mut bad = 0;
    for x in 0..WIDTH {
        let mut sum = [0.; 4];
        for y in 0..HEIGHT {
            let texel = src.sample(2. + x as f32, 1. + y as f32, linear, false);
            for (s, t) in sum.iter_mut().zip(texel) {
                *s += t;
            }
            expected[(y * WIDTH + x) as usize] = sum;
        }
    }
    compare(mid, &expected, 0, linear.into(), &mut bad);

    // The second pass samples the GPU's actual intermediate. At row
    // zero the linear filter also samples the zero border above it.
    for y in 0..HEIGHT {
        let mut sum = [0.; 4];
        for x in 0..WIDTH {
            let texel = mid.sample(1. + x as f32, y as f32, linear, false);
            for (s, t) in sum.iter_mut().zip(texel) {
                *s += t;
            }
            expected[(y * WIDTH + x) as usize] = sum;
        }
    }
    compare(dst, &expected, 1, linear.into(), &mut bad);
    let mode = if linear {
        "linear, clamp to zero"
    } else {
        "nearest, clamp to edge"
    };
    check!(
        run,
        bad == 0,
        "MPS integral ({mode}): {bad} mismatching texel(s)"
    );
    run.passed += i32::from(bad == 0);
}

pub(super) fn mps(run: &mut Run, directory: &CStr, random: &mut Random) {
    let mut stages = Vec::new();
    for kernel in KERNELS {
        let file = path::<1024>(directory, &[b"mps/", kernel.to_bytes(), b".bc"].concat());
        let Some(code) = read(&file) else {
            println!(
                "  (skipping MPS integral kernels: no {})",
                file.to_string_lossy()
            );
            return;
        };
        let Some(pipeline) = Compute::make(run, (kernel, &code)) else {
            return;
        };
        stages.push((pipeline, code));
    }
    for linear in [false, true] {
        let mut src = Image::new(run, WIDTH + 3, HEIGHT + 2, 70);
        let mid = Image::new(run, WIDTH + 1, HEIGHT + 1, 125);
        let dst = Image::new(run, WIDTH + 1, HEIGHT + 1, 125);
        src.randomize(random);
        let params = [
            [2u16, 1, 1, 0, WIDTH as u16, HEIGHT as u16],
            [1u16, 0, 0, 1, WIDTH as u16, HEIGHT as u16],
        ];
        let mut bindings = Bindings::empty();
        let address = if linear { 4 } else { 0 };
        bindings.set_sampler(
            0,
            Sampler::fixture(linear, linear, [address, address, 0], false),
        );
        let mut ok = true;
        for (i, (source, destination)) in [(&src, &mid), (&mid, &dst)].into_iter().enumerate() {
            bindings.set_buffer(0, Binding::upload(params[i].as_ptr().cast(), 12));
            bindings.set_texture(0, source.binding());
            bindings.set_texture(1, destination.binding());
            let suffix = if linear { " (linear)" } else { "" };
            let name = format!("{}{suffix}", KERNELS[i].to_str().unwrap());
            let groups = if i == 0 { [2, 1] } else { [1, 1] };
            // SAFETY: The six ushorts and both live BOs are retained until
            // completion. Always attempt the rows pass, even on failure.
            ok &= unsafe {
                stages[i]
                    .0
                    .run(run, &name, &bindings, groups, [32, 1], None)
            };
        }
        if ok && run.hardware {
            reference(run, &src, &mid, &dst, linear);
        }
        src.retain();
        mid.retain();
        dst.retain();
    }
    for (pipeline, code) in stages {
        drop(pipeline);
        drop(code);
    }
}
