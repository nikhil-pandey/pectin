//! setThreadgroupMemoryLength captures from tg_capture. The first four
//! dispatches isolate dynamic lengths, by-reference arguments and the
//! kernel's own shared array at the 32 KiB device limit.
use super::{Run, compute::Compute, message, path, read};
use crate::compiler_ffi::Bindings;
use crate::pass_ffi::Buffer as Binding;
use core::ffi::{CStr, c_char, c_int};

const FUNCTIONS: [&CStr; 3] = [c"tg_rev", c"tg_mix", c"tg_hist"];

fn limits(run: &mut Run, reverse: &Compute, mix: &Compute) {
    let mask = reverse.info().threadgroup_mask();
    check!(
        run,
        mask == 1 && reverse.info().threadgroup_size(0) == 0,
        "tg_rev: one threadgroup buffer, a pointer (mask {mask:x})"
    );
    let mask = mix.info().threadgroup_mask();
    let size = mix.info().threadgroup_size(2);
    let shared = mix.static_shared();
    check!(
        run,
        mask == 7 && size == 16 && shared == 256,
        "tg_mix: threadgroup buffers 0-2 (the float4 reference needs 16 bytes), 256 bytes of its own ({mask:x}, {size}, {shared})"
    );
    check!(
        run,
        reverse.max_threads() == 1024 && mix.max_threads() == 1024,
        "tg_rev, tg_mix: threadgroups of up to 1024 threads (coarsened onto 256-invocation workgroups) ({}, {})",
        reverse.max_threads(),
        mix.max_threads()
    );

    let storage = run.buffer(65536, c"tg_neg").expect("threadgroup scratch");
    let mut bindings = Bindings::empty();
    let k = 4u32;
    bindings.set_buffer(0, storage.binding(0, 32768));
    let mut second = storage.binding(0, 32768);
    second.va += 32768;
    bindings.set_buffer(1, second);
    bindings.set_buffer(2, Binding::upload((&raw const k).cast(), 4));
    let mut error = [0; 512];
    // SAFETY: The two address ranges lie in the live scratch BO. The
    // upload borrows k until both synchronous dispatches have returned.
    let ok = unsafe { reverse.dispatch(&bindings, [1; 3], [64, 1, 1], None, &mut error) };
    check!(
        run,
        !ok && message(&error).contains("has no length"),
        "tg_rev without setThreadgroupMemoryLength refused ({})",
        message(&error)
    );
    bindings.threadgroup(0, 32769);
    // SAFETY: Only the first threadgroup memory request changed.
    let ok = unsafe { reverse.dispatch(&bindings, [1; 3], [64, 1, 1], None, &mut error) };
    check!(
        run,
        !ok && message(&error).contains("maxThreadgroupMemoryLength"),
        "tg_rev with 32769 bytes refused ({})",
        message(&error)
    );

    let mut bindings = Bindings::empty();
    bindings.set_buffer(0, storage.binding(0, 65536));
    bindings.threadgroup(0, 32768 - 256 - 256);
    bindings.threadgroup(1, 256);
    // SAFETY: Each of the 64 threads writes a word into the scratch BO.
    let ok = unsafe { mix.dispatch(&bindings, [1; 3], [64, 1, 1], None, &mut error) };
    check!(
        run,
        !ok && message(&error).contains("maxThreadgroupMemoryLength"),
        "tg_mix: its own 256 bytes + 32256 + 256 + 16 refused ({})",
        message(&error)
    );
    bindings.threadgroup(0, 32768 - 256 - 256 - 16);
    // SAFETY: The same scratch BO stays live and unmoved through dispatch.
    let ok = unsafe { mix.dispatch(&bindings, [1; 3], [64, 1, 1], None, &mut error) };
    check!(
        run,
        ok,
        "tg_mix: its own 256 bytes + 32240 + 256 + 16 (= 32768) runs ({})",
        message(&error)
    );
}

struct Case {
    function: usize,
    threads: u32,
    groups: u32,
    k: u32,
    lengths: [u32; 3],
}

impl Case {
    fn parse(mut description: Vec<u8>) -> Option<Self> {
        // SAFETY: Use the capture format's exact scanf widths and unsigned
        // conversions, including the treatment of leading whitespace.
        unsafe extern "C" {
            fn sscanf(input: *const c_char, format: *const c_char, ...) -> c_int;
        }
        description.push(0);
        let mut name = [0u8; 16];
        let [mut threads, mut groups, mut k, mut a, mut b, mut c] = [0u32; 6];
        // SAFETY: The input is terminated, %15s fits name including NUL,
        // and the six disjoint u32 slots match unsigned int on Darwin.
        let count = unsafe {
            sscanf(
                description.as_ptr().cast(),
                c"%15s %u %u %u %u %u %u".as_ptr(),
                name.as_mut_ptr().cast::<c_char>(),
                &raw mut threads,
                &raw mut groups,
                &raw mut k,
                &raw mut a,
                &raw mut b,
                &raw mut c,
            )
        };
        if count != 7 || threads == 0 || groups == 0 {
            return None;
        }
        let function = FUNCTIONS
            .iter()
            .position(|&f| f == CStr::from_bytes_until_nul(&name).unwrap())?;
        Some(Self {
            function,
            threads,
            groups,
            k,
            lengths: [a, b, c],
        })
    }

    fn words(&self) -> usize {
        match self.function {
            0 => self.threads as usize * self.groups as usize * self.k as usize,
            1 => self.threads as usize * self.groups as usize,
            _ => 256u32.wrapping_mul(self.groups) as usize,
        }
    }

    fn compare(&self, name: &str, got: &[u8], reference: &[u8]) -> usize {
        let mut bad = 0;
        for (i, (&a, &b)) in got
            .as_chunks::<4>()
            .0
            .iter()
            .zip(reference.as_chunks::<4>().0.iter())
            .enumerate()
        {
            let got = u32::from_ne_bytes(a);
            let expected = u32::from_ne_bytes(b);
            let same = if self.function == 2 {
                got == expected
            } else {
                let reference = f32::from_bits(expected);
                (f32::from_bits(got) - reference).abs() <= 1e-5 + 1e-6 * reference.abs()
            };
            if !same {
                if bad < 3 {
                    println!("  {name} word {i}: V3D {got:08x}, Apple {expected:08x}");
                }
                bad += 1;
            }
        }
        bad
    }
}

pub(super) fn run(run: &mut Run, directory: &CStr) {
    let filename = path::<1200>(directory, b"tg/cases.txt");
    let Some(list) = read(&filename) else {
        println!(
            "  (skipping threadgroup memory: no {})",
            filename.to_string_lossy()
        );
        return;
    };
    let pipelines = FUNCTIONS.map(|name| {
        let filename = path::<1200>(directory, &[b"tg/", name.to_bytes(), b".bc"].concat());
        let code = read(&filename);
        check!(run, code.is_some(), "no {}", filename.to_string_lossy());
        Compute::make(run, (name, &code?))
    });
    if let [Some(reverse), Some(mix), Some(_)] = &pipelines {
        limits(run, reverse, mix);
    }
    let (mut cases, mut ran, mut same) = (0, 0, 0);
    for raw in super::lines(&list) {
        cases += 1;
        let name = String::from_utf8_lossy(raw);
        let file = |suffix: &[u8]| path::<1200>(directory, &[b"tg/", raw, suffix].concat());
        let case = read(&file(b".txt")).and_then(Case::parse);
        check!(run, case.is_some(), "{name}: bad description");
        let Some(case) = case else { continue };
        let Some(pipeline) = &pipelines[case.function] else {
            continue;
        };
        let input = read(&file(b".in"));
        let size = case.words() * 4;
        let reference = read(&file(b".ref")).filter(|v| v.len() == size);
        check!(
            run,
            input.is_some() && reference.is_some(),
            "{name}: incomplete case"
        );
        let (Some(input), Some(reference)) = (input, reference) else {
            continue;
        };
        let mut source = run
            .buffer(input.len().next_multiple_of(256) as u32, c"tg_in")
            .expect("threadgroup input");
        let mut output = run
            .buffer(size.next_multiple_of(256) as u32, c"tg_out")
            .expect("threadgroup output");
        source.write_at(0, &input);
        output.fill_prefix(size, 0xcd);
        let mut bindings = Bindings::empty();
        if case.function == 1 {
            bindings.set_buffer(0, output.binding(0, size as u32));
        } else {
            bindings.set_buffer(0, source.binding(0, input.len() as u32));
            bindings.set_buffer(1, output.binding(0, size as u32));
            bindings.set_buffer(2, Binding::upload((&raw const case.k).cast(), 4));
        }
        for (slot, length) in case.lengths.into_iter().enumerate() {
            bindings.threadgroup(slot, length);
        }
        let mut error = [0; 512];
        // SAFETY: Both BOs, the descriptor and the upload word remain
        // stationary and exclusively available throughout dispatch.
        let ok = unsafe {
            pipeline.dispatch(
                &bindings,
                [case.groups, 1, 1],
                [case.threads, 1, 1],
                None,
                &mut error,
            )
        };
        check!(run, ok, "{name}: {}", message(&error));
        ran += usize::from(ok);
        if ok && run.hardware {
            // SAFETY: The output prefix was initialized before dispatch,
            // which is now complete. Leave allocation padding unread.
            let got = unsafe { output.prefix(size) };
            let bad = case.compare(&name, got, &reference);
            check!(run, bad == 0, "{name}: {bad} words differ from Apple's GPU");
            if bad == 0 {
                same += 1;
                run.passed += 1;
            }
        }
        drop(source);
        drop(output);
    }
    drop(list);
    drop(pipelines);
    let suffix = if run.hardware {
        ""
    } else {
        " (their output is compared with --hw)"
    };
    println!(
        "  threadgroup memory: {ran} of {cases} cases run (setThreadgroupMemoryLength 16 bytes .. 32 KB){suffix}"
    );
    if run.hardware {
        let suffix = if same == ran && ran == cases {
            ": all"
        } else {
            ""
        };
        println!("  threadgroup memory: {same} of {ran} match Apple's GPU{suffix}");
    }
}
