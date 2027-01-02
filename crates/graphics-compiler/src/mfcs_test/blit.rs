//! Preserve the plug-in's word-aligned bindings and compare the entire
//! destination, including every byte surrounding the requested ranges.
use super::{Run, compute::Compute, embedded, message};
use crate::compiler_ffi::Bindings;
use crate::pass_ffi::Buffer as Binding;

pub(super) fn fill(run: &mut Run) {
    let Some(pipeline) = Compute::make(run, embedded::fill()) else {
        return;
    };
    let mut error = [0; 512];
    let mut cases = 0;
    let mut bad = 0;
    let lengths = [1, 2, 3, 4, 5, 7, 8, 9, 63, 64, 65, 1000, 4096, 100003];
    for (li, loc) in [0u32, 1, 2, 3, 4, 5, 7, 64, 4093].into_iter().enumerate() {
        for (ni, len) in lengths.into_iter().enumerate() {
            let size = loc + len + 64;
            let value = (0xa5 ^ (li * 16 + ni)) as u8;
            let mut output = run.buffer(size, c"fill_buf").expect("fill buffer");
            let mut reference: Vec<_> = (0..size).map(|i| (i * 7 + 1) as u8).collect();
            output.write(&reference);
            reference[loc as usize..(loc + len) as usize].fill(value);

            let params = [loc & 3, len, u32::from(value) * 0x01010101, 0];
            let mut bindings = Bindings::empty();
            let offset = loc & !3;
            bindings.set_buffer(0, output.binding(offset, size - offset));
            bindings.set_buffer(
                1,
                Binding::upload(params.as_ptr().cast(), size_of_val(&params) as u32),
            );
            let words = ((loc & 3) + len).div_ceil(4);
            // SAFETY: Retain the BO and all four uploaded words through dispatch.
            let ok = unsafe {
                pipeline.dispatch(
                    &bindings,
                    [words.div_ceil(64), 1, 1],
                    [64, 1, 1],
                    Some([words, 1, 1]),
                    &mut error,
                )
            };
            check!(run, ok, "fill {loc}+{len}: {}", message(&error));
            cases += 1;
            if ok && run.hardware {
                // SAFETY: The entire BO was filled before the synchronous job.
                let result = unsafe { output.bytes() };
                if let Some(i) = result.iter().zip(&reference).position(|(a, b)| a != b) {
                    check!(
                        run,
                        false,
                        "fill {loc}+{len}: byte {i} is 0x{:02x}, expected 0x{:02x}",
                        result[i],
                        reference[i]
                    );
                    bad += 1;
                }
            }
        }
    }
    drop(pipeline);
    if run.hardware && bad == 0 {
        println!("  fillBuffer: {cases} ranges exact on V3D");
        run.passed += 1;
    }
}

fn copy_case(
    run: &mut Run,
    pipeline: &Compute,
    [dst, dp, src, sp, bytes, rows]: [u32; 6],
    bad: &mut u32,
) -> bool {
    let dsize = dst + (rows - 1) * dp + bytes + 37;
    let ssize = src + (rows - 1) * sp + bytes + 29;
    let mut output = run.buffer(dsize, c"copy_dst").expect("copy destination");
    let mut input = run.buffer(ssize, c"copy_src").expect("copy source");
    let old = |i: u32| (i * 13 + 5) as u8;
    let mut reference: Vec<_> = (0..dsize).map(old).collect();
    output.write(&reference);
    input.write(
        &(0..ssize)
            .map(|i| (i * 7 + 1 + (i >> 8)) as u8)
            .collect::<Vec<_>>(),
    );
    // SAFETY: All input bytes are initialized, and no GPU has used the BO yet.
    let source = unsafe { input.bytes() };
    for row in 0..rows {
        let d = dst + row * dp;
        let s = src + row * sp;
        reference[d as usize..(d + bytes) as usize]
            .copy_from_slice(&source[s as usize..(s + bytes) as usize]);
    }

    let words = (3 + bytes).div_ceil(4);
    let params = [dst & 3, src & 3, bytes, rows, dp, sp, words, 0];
    let mut bindings = Bindings::empty();
    bindings.set_buffer(0, output.binding(dst & !3, dsize - (dst & !3)));
    bindings.set_buffer(1, input.binding(src & !3, ssize - (src & !3)));
    bindings.set_buffer(
        2,
        Binding::upload(params.as_ptr().cast(), size_of_val(&params) as u32),
    );
    let mut error = [0; 512];
    // SAFETY: Both mapped BOs and the eight-word upload are retained until the job finishes.
    let ok = unsafe {
        pipeline.dispatch(
            &bindings,
            [words.div_ceil(64), rows, 1],
            [64, 1, 1],
            Some([words, rows, 1]),
            &mut error,
        )
    };
    check!(
        run,
        ok,
        "copy {rows} rows of {bytes} bytes ({src}/{sp} -> {dst}/{dp}): {}",
        message(&error)
    );
    if ok && run.hardware {
        // SAFETY: Every output byte was initialized before dispatch and
        // the completed job made the destination available to the CPU.
        let result = unsafe { output.bytes() };
        if let Some(i) = result.iter().zip(&reference).position(|(a, b)| a != b) {
            check!(
                run,
                false,
                "copy {rows} rows of {bytes} bytes ({src}/{sp} -> {dst}/{dp}): byte {i} is 0x{:02x}, expected 0x{:02x}",
                result[i],
                reference[i]
            );
            let (mut different, mut untouched, mut zero) = (0, 0, 0);
            for (index, (&got, &expected)) in result.iter().zip(&reference).enumerate() {
                if got != expected {
                    different += 1;
                    untouched += i32::from(got == old(index as u32));
                    zero += i32::from(got == 0);
                }
            }
            println!(
                "  copy {bytes} bytes: {different} bytes differ, {untouched} still hold the destination's old value, {zero} are 0"
            );
            *bad += 1;
        }
    }
    drop(output);
    drop(input);
    ok
}

pub(super) fn copy(run: &mut Run) {
    let Some(pipeline) = Compute::make(run, embedded::copy()) else {
        return;
    };
    let mut cases = 0;
    let mut bad = 0;
    for src in [0, 1, 2, 3, 5] {
        for dst in [0, 1, 2, 3, 6] {
            for bytes in [1, 2, 3, 4, 5, 9, 65, 4097] {
                cases += i32::from(copy_case(
                    run,
                    &pipeline,
                    [dst, 0, src, 0, bytes, 1],
                    &mut bad,
                ));
            }
        }
    }
    for layout in [
        [20, 256, 0, 148, 148, 21],
        [0, 3, 2, 3, 3, 40],
        [3, 37, 1, 50, 33, 13],
        [2, 7, 4, 64, 5, 9],
        [1, 1, 0, 2, 1, 100],
        [6, 4, 5, 6, 4, 31],
    ] {
        cases += i32::from(copy_case(run, &pipeline, layout, &mut bad));
    }
    drop(pipeline);
    if run.hardware && bad == 0 {
        println!("  blit copies: {cases} copies exact on V3D");
        run.passed += 1;
    }
}
