//! AIR kernels, CoreImage and MPS use one deterministic stream of input
//! words. A skipped pipeline consumes none of the following case's words.
use super::{Run, compute::Compute, message, path, read};
use crate::compiler_ffi::Bindings;
use crate::pass_ffi::Buffer as Binding;
use crate::render::Constants;
use core::ffi::CStr;

pub(super) mod backdrop;
mod integral;
mod replay;
pub(super) use replay::replay;
mod sampling;
mod texture;
mod transfer;

struct Random(u32);

impl Random {
    fn word(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1103515245).wrapping_add(12345);
        self.0 >> 8
    }
}

fn saxpy(run: &mut Run, air: &[u8], random: &mut Random) {
    let Some(pipeline) = Compute::make(run, (c"k_saxpy", air)) else {
        return;
    };
    const N: u32 = 1000;
    let mut x = run.buffer(N * 4, c"x").expect("saxpy input");
    let mut y = run.buffer(N * 4 + 256, c"y").expect("saxpy output");
    let mut expected = [0f32; N as usize + 64];
    let scale = 2.5f32;
    for (i, value) in expected.iter_mut().enumerate() {
        let input = if i < N as usize {
            let word = (random.word() % 1000) as f32 / 7.;
            x.write_at(i * 4, &word.to_ne_bytes());
            word
        } else {
            0.
        };
        let word = (random.word() % 1000) as f32 / 3.;
        y.write_at(i * 4, &word.to_ne_bytes());
        *value = scale * input + word;
    }
    let mut bindings = Bindings::empty();
    bindings.set_buffer(0, Binding::upload((&raw const scale).cast(), 4));
    bindings.set_buffer(1, x.binding(0, 0));
    bindings.set_buffer(2, y.binding(0, 0));
    // SAFETY: The upload and both allocations remain live. The final
    // workgroup extends past the explicit 1000-thread grid.
    let ok = unsafe { pipeline.run(run, "k_saxpy", &bindings, [16, 1], [64, 1], Some([N, 1, 1])) };
    if ok && run.hardware {
        // SAFETY: Every word including the 64 guards was initialized.
        let got = unsafe { y.bytes() };
        let mut bad = 0;
        for (&bytes, reference) in got.as_chunks::<4>().0.iter().zip(expected) {
            let error = (f32::from_ne_bytes(bytes) - reference).abs();
            bad += usize::from(error > 1e-3 * reference.abs() + 1e-4);
        }
        check!(
            run,
            bad == 0,
            "k_saxpy: {bad} of {} values wrong (incl. 64 guard values past the grid)",
            expected.len()
        );
        run.passed += i32::from(bad == 0);
    }
    x.retain();
    y.retain();
}

fn reverse(run: &mut Run, air: &[u8], random: &mut Random) {
    let Some(pipeline) = Compute::make(run, (c"k_tgrev", air)) else {
        return;
    };
    let mut input = run.buffer(256 * 4, c"in").expect("reverse input");
    let mut output = run.buffer(256 * 4, c"out").expect("reverse output");
    for i in 0..256 {
        input.write_at(4 * i, &random.word().to_ne_bytes());
    }
    output.fill(0);
    let mut bindings = Bindings::empty();
    bindings.set_buffer(0, input.binding(0, 0));
    bindings.set_buffer(1, output.binding(0, 0));
    check!(
        run,
        pipeline.max_threads() == 1024,
        "k_tgrev uses threadgroup memory (coarsenable): max threads {}",
        pipeline.max_threads()
    );
    // SAFETY: The two BOs outlive the synchronous dispatch.
    let ok = unsafe { pipeline.run(run, "k_tgrev", &bindings, [4, 1], [64, 1], None) };
    if ok && run.hardware {
        // SAFETY: Both buffers were fully initialized and are now idle.
        let (src, dst) = unsafe {
            (
                input.bytes().as_chunks::<4>().0,
                output.bytes().as_chunks::<4>().0,
            )
        };
        let mut bad = 0;
        for (i, &bytes) in dst.iter().enumerate() {
            let (group, lane) = (i / 64, i % 64);
            let reference =
                u32::from_ne_bytes(src[group * 64 + 63 - lane]).wrapping_add(group as u32 * 1000);
            bad += usize::from(u32::from_ne_bytes(bytes) != reference);
        }
        check!(run, bad == 0, "k_tgrev: {bad} of 256 values wrong");
        run.passed += i32::from(bad == 0);
    }
    // Keep the original 256-word bindings for both coarsening probes.
    let mut error = [0; 256];
    // SAFETY: Both BOs remain live through these additional submissions.
    let ok = unsafe { pipeline.dispatch(&bindings, [1; 3], [32, 32, 1], None, &mut error) };
    check!(
        run,
        ok,
        "k_tgrev 32x32 coarsening failed: {}",
        message(&error)
    );
    // SAFETY: No mappings are borrowed during this final dispatch.
    let ok = unsafe { pipeline.dispatch(&bindings, [1; 3], [32, 64, 1], None, &mut error) };
    check!(run, !ok, "k_tgrev 32x64 (>1024) group accepted");
    input.retain();
    output.retain();
}

fn constants(run: &mut Run, air: &[u8]) {
    let scale = 2.5f32;
    let offset = 7i32;
    for with_offset in [true, false] {
        let mask = if with_offset { 7 } else { 3 };
        let constants = Constants::pack([mask, 0], |index, row| {
            let data: &[u8] = match index {
                0 => &scale.to_ne_bytes(),
                1 => &[1],
                2 => &offset.to_ne_bytes(),
                _ => unreachable!(),
            };
            for (slot, &byte) in row.iter_mut().zip(data) {
                slot.write(byte);
            }
        })
        .unwrap();
        let mut error = [0; 512];
        let pipeline = Compute::specialize(c"k_fc", air, Some(&constants), &mut error);
        check!(run, pipeline.is_some(), "k_fc: {}", message(&error));
        let Some(pipeline) = pipeline else { continue };
        let output = run.buffer(64 * 4, c"o").expect("constant output");
        let mut bindings = Bindings::empty();
        bindings.set_buffer(0, output.binding(0, 0));
        // SAFETY: The result allocation is live through all four groups.
        let ok = unsafe { pipeline.run(run, "k_fc", &bindings, [4, 1], [16, 1], None) };
        if ok && run.hardware {
            // SAFETY: k_fc writes all 64 words before this CPU read.
            let got = unsafe { output.bytes() };
            let mut bad = 0;
            for (i, &bytes) in got.as_chunks::<4>().0.iter().enumerate() {
                let expected = -(i as f32) * scale + if with_offset { offset as f32 } else { 0. };
                bad += usize::from(f32::from_ne_bytes(bytes) != expected);
            }
            let state = if with_offset { "set" } else { "unset" };
            check!(
                run,
                bad == 0,
                "k_fc (fc_off {state}): {bad} of 64 values wrong"
            );
            run.passed += i32::from(bad == 0);
        }
        output.retain();
    }
}

pub(super) fn run(run: &mut Run, directory: &CStr, air: &[u8]) {
    let mut random = Random(12345);
    saxpy(run, air, &mut random);
    reverse(run, air, &mut random);
    constants(run, air);
    sampling::textures(run, air, &mut random);
    sampling::subsampled(run, air, &mut random);
    integral::core_image(run, directory, &mut random);
    integral::mps(run, directory, &mut random);
    transfer::run(run, directory);
    backdrop::run(run, directory);
}
