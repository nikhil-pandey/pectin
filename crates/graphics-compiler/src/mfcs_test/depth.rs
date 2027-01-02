//! Compare depth bounds against dbt_capture on hardware, and against the
//! actual emitted CFG_BITS and DEPTH_BOUNDS_TEST_LIMITS packets offline.
use super::{Run, message, mfcs, path, read, render};
use crate::pass::creation::Descriptor as Pass;
use crate::pass_ffi::DrawState;
use crate::render_ffi::Descriptor;
use core::ffi::{CStr, c_char, c_int};

#[derive(Default)]
struct Case {
    width: u32,
    height: u32,
    set: u32,
    min: f32,
    max: f32,
    compare: u32,
    write: u32,
    bottom: f32,
    top: f32,
}

impl Case {
    fn parse(mut bytes: Vec<u8>) -> Option<Self> {
        // SAFETY: libc reads a NUL-terminated input and fixed format.
        unsafe extern "C" {
            fn sscanf(input: *const c_char, format: *const c_char, ...) -> c_int;
        }
        bytes.push(0);
        let mut case = Self::default();
        // SAFETY: Each %u receives a separate u32 and each %f a separate
        // f32. The initialized struct owns every field until parsing ends.
        let fields = unsafe {
            sscanf(
                bytes.as_ptr().cast(),
                c"%u %u %u %f %f %u %u %f %f".as_ptr(),
                &raw mut case.width,
                &raw mut case.height,
                &raw mut case.set,
                &raw mut case.min,
                &raw mut case.max,
                &raw mut case.compare,
                &raw mut case.write,
                &raw mut case.bottom,
                &raw mut case.top,
            )
        };
        (fields == 9 && case.width != 0 && case.height != 0).then_some(case)
    }

    fn packets(&self, run: &mut Run, name: &str, stats: mfcs::DepthBounds) {
        let want = if self.set != 0 { 2 } else { 0 };
        check!(
            run,
            stats.errors == 0,
            "dbt {name}: {} validation error(s) in the jobs",
            stats.errors
        );
        check!(
            run,
            stats.bounded == want,
            "dbt {name}: {} of {} draws with the depth bounds test (want {want})",
            stats.bounded,
            stats.draws
        );
        check!(
            run,
            self.set == 0 || (stats.min == self.min && stats.max == self.max),
            "dbt {name}: DEPTH_BOUNDS_TEST_LIMITS [{}, {}] (want [{}, {}])",
            stats.min,
            stats.max,
            self.min,
            self.max
        );
        println!(
            "  dbt {name}: {} of {} draws bounded [{}, {}]",
            stats.bounded, stats.draws, stats.min, stats.max
        );
    }

    fn pixels(
        &self,
        run: &mut Run,
        name: &str,
        pitch: u32,
        output: &[u8],
        reference: &[u8],
    ) -> bool {
        let mut bad = 0;
        for y in 0..self.height as usize {
            for x in 0..self.width as usize {
                let offset = y * pitch as usize + x * 4;
                let got = &output[offset..offset + 4];
                let offset = (y * self.width as usize + x) * 4;
                let want = &reference[offset..offset + 4];
                if got != want {
                    if bad < 3 {
                        println!(
                            "  dbt {name} ({x},{y}): V3D {} {} {} {}, Apple {} {} {} {}",
                            got[0], got[1], got[2], got[3], want[0], want[1], want[2], want[3]
                        );
                    }
                    bad += 1;
                }
            }
        }
        println!(
            "  dbt {name}: {bad} of {} pixels differ",
            self.width * self.height
        );
        check!(run, bad == 0, "dbt {name}: differs from this Mac's GPU");
        bad == 0
    }
}

pub(super) fn run(run: &mut Run, directory: &CStr) {
    let filename = path::<1200>(directory, b"dbt/cases.txt");
    let Some(list) = read(&filename) else {
        println!(
            "  (skipping depth bounds: no {})",
            filename.to_string_lossy()
        );
        return;
    };
    let vertex = read(&path::<1200>(directory, b"dbt/dbt_vs.bc"));
    let fragment = read(&path::<1200>(directory, b"dbt/dbt_fs.bc"));
    let mut error = [0; 512];
    let pipeline = if let (Some(vs), Some(fs)) = (&vertex, &fragment) {
        let mut desc = Descriptor::target_fixture(vs, c"dbt_vs", c"dbt_fs", 70, None);
        desc.split_fragment(fs);
        desc.state.clip_target(252, 1, false);
        // SAFETY: Both AIR blobs outlive this pipeline and every draw.
        let result = unsafe { render::Pipeline::create(&desc, &mut error) };
        check!(run, result.is_some(), "dbt pipeline: {}", message(&error));
        result
    } else {
        check!(run, false, "dbt pipeline: no dbt_vs.bc / dbt_fs.bc");
        None
    };
    let (mut count, mut ran, mut same) = (0, 0, 0);
    let names = list.split(|&byte| byte == 0).next().unwrap();
    for raw in names.split(|&byte| byte == b'\n').filter(|s| !s.is_empty()) {
        let Some(pipeline) = &pipeline else { break };
        count += 1;
        let name = String::from_utf8_lossy(raw);
        let capture =
            |suffix: &[u8]| read(&path::<1200>(directory, &[b"dbt/", raw, suffix].concat()));
        let case = capture(b".txt").and_then(Case::parse);
        let reference = capture(b".out");
        let Some((case, reference)) = case
            .zip(reference)
            .filter(|(case, bytes)| bytes.len() == case.width as usize * case.height as usize * 4)
        else {
            check!(run, false, "dbt {name}: incomplete case");
            continue;
        };
        let (w, h) = (case.width, case.height);
        let pitch = (w * 4 + 63) & !63;
        let mut color = run.buffer(pitch * h, c"dbt_c").expect("depth bounds color");
        color.fill(0x5a);
        let (handle, va) = color.address();
        let pass = Pass::depth_bounds_fixture(handle, va, w, h, pitch);
        let mut draw = DrawState::new(pipeline.raw(), w, h, 3, 6);
        draw.depth(7, 1);
        let colors = [[0., 0., 0., 1.], [1., 0., 0., 1.]];
        let quads = [
            [-1., -1., 0., 1.],
            [0., -1., 1., 1.],
            [-1., -1., 1., 0.],
            [-1., 0., 1., 1.],
        ];
        let depths = [0.2, 0.8, case.bottom, case.top];
        if !run.hardware {
            // SAFETY: The shared offline device remains live and all
            // earlier passes have finished before the capture starts.
            unsafe { mfcs::begin(run.device) };
        }
        // SAFETY: Keep the complete attachment, pipeline and uploads
        // alive through completion of this synchronous four-draw pass.
        let good = unsafe {
            render::encode(&pass, &mut error, |pass, error| {
                for i in 0..4 {
                    if i == 2 {
                        draw.bounds(case.set as u8, case.min, case.max);
                        draw.depth(case.compare as u8, case.write as u8);
                    }
                    draw.upload(true, 0, &quads[i]);
                    draw.upload(true, 1, core::slice::from_ref(&depths[i]));
                    draw.upload(false, 0, &colors[i / 2]);
                    if !draw.submit(pass, error) {
                        return false;
                    }
                }
                true
            })
            .is_some()
        };
        let stats = (!run.hardware).then(mfcs::end);
        check!(run, good, "dbt {name}: {}", message(&error));
        if good {
            ran += 1;
            if let Some(stats) = stats {
                case.packets(run, &name, stats);
            } else {
                // SAFETY: The whole BO was initialized before the
                // synchronous pass. The GPU has released it for reading.
                let pixels = unsafe { color.bytes() };
                if case.pixels(run, &name, pitch, pixels, &reference) {
                    same += 1;
                    run.passed += 1;
                }
            }
        }
    }
    drop(pipeline);
    let suffix = if run.hardware {
        ""
    } else {
        " (their output is compared with --hw)"
    };
    println!("  depth bounds: {ran} of {count} cases run{suffix}");
    if run.hardware {
        println!("  depth bounds: {same} of {count} match this Mac's GPU");
    }
}
