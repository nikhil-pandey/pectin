//! Offline dispatchThreads and dispatchThreadgroups cases from
//! tests/graphics/test_partial_groups.c. Compare all three output vectors
//! of every grid position, including untouched positions outside the grid.

mod execute;
mod mesa;

use super::{
    Buffer, Dimensions, File, Fixture, KernelOptions, Read, create_buffer, create_pipeline,
    destroy_pipeline, diagnostic, dispatch_compute, pectin_fixture_grid,
};
use crate::compiler_ffi::Bindings;
use core::cell::RefCell;
use core::ffi::{CStr, c_void};
use core::ptr;
use mesa::{Number, Shader};
use pectin_graphics_v3d::compiler::{ComputeDispatch, ComputeStage, clear_compute_submissions};

const BOUNDS: Dimensions = [128, 64, 8];
const WORDS: usize = 16;
const ROUNDS: u32 = 3;
const V3D_MAX_WG: usize = 256;
const UNWRITTEN: u32 = 0xeeeeeeee;
type Ptr = *mut c_void;

// SAFETY: The native compiler lends these two fields from the retained
// pipeline after synchronous compilation and submission.
unsafe extern "C" {
    fn pectin_fixture_versions(pipeline: Ptr, bounded: &mut u8) -> u32;
}

struct Output {
    out: &'static Buffer,
    rounds: &'static Buffer,
    writes: Vec<u8>,
    stuck: u32,
    failed: bool,
    what: String,
}

impl Output {
    fn fail(&mut self, why: impl core::fmt::Display) {
        eprintln!("FAIL {}: {why}", self.what);
        self.failed = true;
    }

    fn load(&self, params: bool, offset: usize) -> u32 {
        // SAFETY: During the submission the compiler lock pins the scratch
        // mapping. PARAM_GRID begins at byte zero of the 4512-byte parameter
        // block. The other UBO is the retained rounds buffer.
        unsafe {
            let source = if params {
                assert!(offset + 4 <= 4512);
                pectin_fixture_grid().cast::<u8>()
            } else {
                assert!(offset + 4 <= self.rounds.size as usize);
                self.rounds.map.cast::<u8>().cast_const()
            };
            source.add(offset).cast::<u32>().read_unaligned()
        }
    }

    fn store(&mut self, index: u32, to: u32, values: &[Number]) {
        if index != 0 || !to.is_multiple_of(16) || to >= self.out.size {
            self.fail("a thread past the grid stores");
            return;
        }
        assert!(to as usize + size_of::<u32>() * values.len() <= self.out.size as usize);
        // SAFETY: This synchronous interpreter exclusively writes the mapped
        // output. The checked destination is aligned and covers every word.
        unsafe {
            let dest = self.out.map.cast::<u32>().add(to as usize / 4);
            for (i, value) in values.iter().enumerate() {
                dest.add(i).write(value.word());
            }
        }
        let written = &mut self.writes[to as usize / 16];
        *written = written.wrapping_add(1);
    }

    fn verify(&mut self, kernel: &CStr, grid: Dimensions, local: Dimensions, groups: Dimensions) {
        let mut bad = 0;
        for i in 0..BOUNDS.into_iter().product::<u32>() {
            let [width, height, _] = BOUNDS;
            let at = [i % width, i / width % height, i / width / height];
            let inside = (0..3).all(|axis| at[axis] < grid[axis]);
            let mut want = [UNWRITTEN; 12];
            if inside {
                want.fill(0);
                let mut threads = 1;
                for axis in 0..3 {
                    want[axis] = at[axis] / local[axis];
                    want[4 + axis] = at[axis] % local[axis];
                    want[8 + axis] = groups[axis];
                    threads *= local[axis].min(grid[axis] - want[axis] * local[axis]);
                }
                want[7] = (want[6] * local[1] + want[5]) * local[0] + want[4];
                if kernel != c"plain" {
                    want[11] = threads * if kernel == c"loop" { ROUNDS } else { 1 };
                }
                if kernel == c"sizes" {
                    want = [0; 12];
                    want[..3].copy_from_slice(&grid);
                    want[4..7].copy_from_slice(&local);
                }
            }
            let i = i as usize;
            let writes: [u8; 3] = self.writes[i * 4..i * 4 + 3].try_into().unwrap();
            // SAFETY: Each 16-word record was initialized before dispatch
            // and the interpreter has finished updating it.
            let got = unsafe {
                self.out
                    .map
                    .cast::<u32>()
                    .add(i * WORDS)
                    .cast::<[u32; 12]>()
                    .read()
            };
            if writes == [u8::from(inside); 3] && got == want {
                continue;
            }
            if bad == 0 {
                self.fail(format_args!(
                    "thread {} {} {} ran {} times, was told {}, want {}",
                    at[0],
                    at[1],
                    at[2],
                    writes[0],
                    report(got),
                    report(want)
                ));
            }
            bad += 1;
        }
        if bad != 0 {
            eprintln!("     {bad} threads are wrong");
        }
    }
}

fn report(v: [u32; 12]) -> String {
    format!(
        "{} {} {}, {} {} {}, {}, {} {} {}, {}",
        v[0], v[1], v[2], v[4], v[5], v[6], v[7], v[8], v[9], v[10], v[11]
    )
}

struct Run {
    output: Output,
    shaders: Vec<(*const c_void, Shader)>,
    limits: u32,
}

// dispatch_compute is synchronous. Keep the active case on this thread while
// native compiler locks are held, with no borrow spanning a call back into
// the Rust compiler. Other pipeline fixtures have no active case.
std::thread_local! {
    static ACTIVE: RefCell<Option<Run>> = const { RefCell::new(None) };
}

/// # Safety
/// The stage must still own the lowered shader and its output slot.
pub(crate) unsafe fn capture(stage: &ComputeStage) {
    ACTIVE.with_borrow_mut(|active| {
        if let Some(run) = active {
            let (shader, pipeline) = stage.capture_inputs();
            // SAFETY: V3D has not taken the root yet. The interpreter owns
            // a separate clone while normal compilation consumes the original.
            let copy = unsafe { Shader::capture(shader) };
            run.limits += copy.limits;
            assert!(run.shaders.len() < 64);
            run.shaders.push((pipeline, copy));
        }
    });
}

pub(crate) fn observe(dispatch: &ComputeDispatch) {
    ACTIVE.with_borrow_mut(|active| {
        if let Some(run) = active {
            let (pipeline, base, count, total) = dispatch.submitted_grid();
            let (_, shader) = run
                .shaders
                .iter()
                .rev()
                .find(|(cp, _)| *cp == pipeline)
                .expect("submitted shader must have been captured");
            execute::submit(shader, &mut run.output, base, count, total);
        }
    });
}

impl Run {
    fn check(
        mut self,
        fixture: &Fixture,
        kernel: &CStr,
        threads: bool,
        amount: Dimensions,
        local: Dimensions,
        boxes: u32,
    ) -> Self {
        self.output.what = format!(
            "{}, {}x{}x{} {} in {}x{}x{}",
            kernel.to_string_lossy(),
            amount[0],
            amount[1],
            amount[2],
            if threads { "threads" } else { "groups" },
            local[0],
            local[1],
            local[2],
        );
        let mut module = [0; 1 << 16];
        let mut size = 0;
        if let Ok(file) = File::open("partial_groups.bc") {
            let mut source = file.take(module.len() as u64);
            while let Ok(n) = source.read(&mut module[size..]) {
                if n == 0 {
                    break;
                }
                size += n;
            }
        }
        let mut error = [0; 512];
        // SAFETY: The assembled module and kernel name outlive this pipeline.
        let pipeline = unsafe {
            create_pipeline(
                module.as_ptr(),
                size,
                kernel.as_ptr(),
                KernelOptions::default(),
                error.as_mut_ptr(),
                error.len(),
            )
        };
        if pipeline.is_null() {
            self.output.fail(diagnostic(&error));
            return self;
        }
        let grid = if threads {
            amount
        } else {
            core::array::from_fn(|i| amount[i] * local[i])
        };
        let groups = core::array::from_fn(|i| grid[i].div_ceil(local[i]));
        let output = &mut self.output;
        let out = output.out;
        let rounds = output.rounds;
        let mut bindings = Bindings::output(out.handle, out.offset, out.size);
        bindings.bind(1, rounds.handle, rounds.offset, rounds.size);
        // SAFETY: The mappings and backend log are idle between dispatches.
        unsafe {
            out.map.write_bytes(0xee, out.size as usize);
            clear_compute_submissions(fixture.backend);
        }
        output.writes.fill(0);
        output.stuck = 0;
        self.limits = 0;
        ACTIVE.set(Some(self));
        // SAFETY: The current thread keeps the entire case, pipeline and
        // input buffers live for the synchronous sequence of slices.
        let ok = unsafe {
            dispatch_compute(
                pipeline,
                &bindings,
                &groups,
                &local,
                if threads { &grid } else { ptr::null() },
                error.as_mut_ptr(),
                error.len(),
            )
        };
        let mut run = ACTIVE.take().unwrap();
        let output = &mut run.output;
        if ok == 0 {
            output.fail(diagnostic(&error));
            return run;
        }
        let stuck = output.stuck;
        if stuck > 0 {
            output.fail(format_args!(
                "{stuck} times a hardware thread does not come to a barrier that others wait at"
            ));
        }
        if kernel == c"sizes" {
            run.limits = 0;
        }
        let mut bounded = 0;
        // SAFETY: No dispatch can mutate the list between this read and destruction.
        let versions = unsafe { pectin_fixture_versions(pipeline, &mut bounded) };
        if versions != boxes.max(1)
            || (boxes != 0 && run.limits != 0)
            || (boxes == 0 && bounded != u8::from(threads))
        {
            output.fail(format_args!(
                "{versions} shaders that read the grid's size {} times, want {}{}",
                run.limits,
                boxes.max(1),
                if boxes != 0 {
                    " that do not"
                } else {
                    ", as for any other grid"
                }
            ));
        }
        output.verify(kernel, grid, local, groups);
        // SAFETY: Submission has finished. Release the real pipeline first,
        // then the private shader roots in reverse capture order.
        unsafe { destroy_pipeline(pipeline) };
        while run.shaders.pop().is_some() {}
        run
    }
}

pub(super) fn run(fixture: &Fixture) -> bool {
    let buffer = |bytes, name: &CStr| {
        // SAFETY: These offline buffers live until process exit. Their
        // records are stable while only the mappings are written.
        let raw = unsafe { create_buffer(fixture.device.as_ptr(), bytes, name, true) };
        // SAFETY: A successful allocation supplies a fully initialized BO.
        unsafe { raw.cast::<Buffer>().as_ref() }.expect("offline buffer")
    };
    let out = buffer(
        BOUNDS.into_iter().product::<u32>() * WORDS as u32 * 4,
        c"out",
    );
    let rounds = buffer(4096, c"rounds");
    let writes = vec![0; out.size as usize / 16];
    // SAFETY: The mapped rounds UBO has at least one aligned u32.
    unsafe { rounds.map.cast::<u32>().write(ROUNDS) };
    let mut run = Run {
        output: Output {
            out,
            rounds,
            writes,
            stuck: 0,
            failed: false,
            what: String::new(),
        },
        shaders: Vec::new(),
        limits: 0,
    };
    let partial = [
        ([40, 8, 1], [32, 8, 1], 2),
        ([16, 50, 1], [16, 8, 1], 2),
        ([100, 50, 1], [16, 8, 1], 4),
        ([13, 11, 7], [4, 4, 4], 8),
        ([5, 3, 1], [8, 8, 1], 1),
        ([5, 18, 1], [8, 8, 1], 2),
        ([45, 21, 1], [32, 16, 1], 4),
        ([50, 40, 1], [32, 32, 1], 4),
    ];
    let kernels = [c"once", c"loop", c"sizes", c"plain"];
    for (amount, local, boxes) in partial {
        for kernel in kernels {
            let guarded =
                kernel == c"plain" && local.into_iter().product::<u32>() <= V3D_MAX_WG as u32;
            run = run.check(
                fixture,
                kernel,
                true,
                amount,
                local,
                if guarded { 0 } else { boxes },
            );
        }
    }
    for kernel in kernels {
        run = run.check(fixture, kernel, true, [48, 16, 1], [16, 8, 1], 0);
        run = run.check(fixture, kernel, false, [3, 2, 1], [16, 8, 1], 0);
        if kernel != c"plain" {
            run = run.check(fixture, kernel, true, [64, 32, 1], [32, 16, 1], 0);
            run = run.check(fixture, kernel, false, [2, 2, 1], [32, 16, 1], 0);
        }
    }
    if !run.output.failed {
        println!(
            "PASS partial groups: with a barrier each hardware thread comes to it, each thread of the grid runs once and knows its place; whole groups, and small ones without a barrier, take one shader as before"
        );
    }
    !run.output.failed
}
