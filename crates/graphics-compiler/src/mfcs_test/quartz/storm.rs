//! Check deferred pipeline creation, cancellation and reuse before any
//! other workload starts background workers. Poll at the captured cadence.
use super::*;
use crate::mfcs_test::{Ptr, monotonic};
use crate::render_ffi::{capture_cancel, integer_setting, set_thread_limit};
use core::ffi::c_int;
use core::ptr::null_mut;

// SAFETY: The native query locks the queue when counting pending jobs.
// Each output is optional and exclusive.
unsafe extern "C" {
    fn mfrp_debug_counts(
        translations: Option<&mut u64>,
        compiles: Option<&mut u64>,
        queued: Option<&mut u32>,
        threads: Option<&mut u32>,
    );
}

fn counts(
    translations: Option<&mut u64>,
    compiles: Option<&mut u64>,
    queued: Option<&mut u32>,
    threads: Option<&mut u32>,
) {
    // SAFETY: The optional references are disjoint for this complete call.
    unsafe { mfrp_debug_counts(translations, compiles, queued, threads) }
}

fn footprint() -> (u64, u64) {
    // Darwin mach/task_info.h uses 4-byte packing. The SDK checks in
    // compiler_abi.c cover both selected fields and the full buffer.
    #[repr(C, packed(4))]
    struct VmInfo {
        before: [u64; 18],
        physical: u64,
        address_range: [u64; 2],
        peak: i64,
        extra: [u8; 196],
    }
    const _: () = {
        assert!(size_of::<VmInfo>() == 372 && align_of::<VmInfo>() == 4);
        assert!(core::mem::offset_of!(VmInfo, physical) == 144);
        assert!(core::mem::offset_of!(VmInfo, peak) == 168);
    };
    // SAFETY: LP64 mach_task_self() reads the process's Mach port,
    // and task_info writes at most the supplied count of natural_t words.
    unsafe extern "C" {
        static mut mach_task_self_: u32;
        fn task_info(task: u32, flavor: u32, info: &mut VmInfo, count: &mut u32) -> c_int;
    }
    let mut count = (size_of::<VmInfo>() / 4) as u32;
    // SAFETY: All fields are integers. Initialize any trailing words
    // that the running kernel may omit on a successful short reply.
    let mut info: VmInfo = unsafe { core::mem::zeroed() };
    // SAFETY: Both outputs are disjoint and the task port is process-wide.
    if unsafe { task_info(mach_task_self_, 22, &mut info, &mut count) } == 0 {
        (info.physical, info.peak as u64)
    } else {
        (0, 0)
    }
}

fn now() -> f64 {
    let [sec, nsec] = monotonic();
    sec as f64 * 1e3 + nsec as f64 / 1e6
}

fn pause(ms: i64) {
    // SAFETY: Darwin timespec holds two signed LP64 values.
    unsafe extern "C" {
        fn nanosleep(interval: &[i64; 2], remaining: *mut [i64; 2]) -> c_int;
    }
    // SAFETY: The requested 50 or 100 ms is less than one second.
    // The original poll discards any time remaining on interruption.
    unsafe { nanosleep(&[0, ms * 1_000_000], null_mut()) };
}

struct Case {
    name: CString,
    program: Program,
    draw: DrawState,
    first: Option<render::Pipeline>,
    second: Option<render::Pipeline>,
}

impl Case {
    fn load(section: &Section<'_>, cache: &mut Cache, raw: &[u8]) -> Result<Self, String> {
        let name = CString::new(&raw[..raw.len().min(127)]).unwrap();
        let file = path::<1200>(
            section.directory,
            &[b"wss/", name.as_bytes(), b".txt"].concat(),
        );
        let text = read(&file).ok_or_else(|| format!("no {}", file.to_string_lossy()))?;
        let mut template = Template::default();
        let mut draw = DrawState::capture();
        for line in records::<512>(&text) {
            if template.stage(&line).is_some() {
                continue;
            }
            if let Some([slot, width, height, pixel_format, kind, layers]) = numbers(&line, b"ftex")
            {
                if slot < SLOTS as u32 {
                    // Only the variant key is queried, no draws are submitted.
                    draw.texture(
                        slot as usize,
                        Texture {
                            handle: 1,
                            va: 1,
                            width,
                            height,
                            pitch: width * bpp(pixel_format),
                            pixel_format,
                            kind: if kind == 7 { 4 } else { 0 },
                            layers: layers.max(1),
                            ..Texture::default()
                        },
                    );
                }
            } else if line.to_bytes().starts_with(b"fsamp") {
                sampler(&line, &mut draw);
            } else {
                template.description(&line);
            }
        }
        let program = template
            .prepare(section, cache, true)
            .map_err(|e| match e {
                PreparationError::Missing(message) | PreparationError::Constants(_, message) => {
                    message
                }
            })?;
        Ok(Self {
            name,
            program,
            draw,
            first: None,
            second: None,
        })
    }

    fn raw(&self) -> Ptr {
        self.first
            .as_ref()
            .map_or(null_mut(), render::Pipeline::raw)
    }

    fn variants(&self) -> u32 {
        let Some(pipeline) = &self.first else {
            return 0;
        };
        // SAFETY: The creator reference pins the native variant list during
        // the locked traversal. No translation status output is requested.
        unsafe { crate::render_ffi::capture_status(pipeline.raw()).1 }
    }

    fn close(&mut self) {
        self.first = None;
        self.second = None;
    }
}

fn drain(cases: &mut [Case], refused: &mut i32, timeout: f64) -> i32 {
    let start = now();
    let mut error = [0; 512];
    loop {
        let (mut ready, mut bad) = (0, 0);
        for case in &mut *cases {
            case.draw.pipeline(case.raw());
            // SAFETY: Each live pipeline stays retained throughout polling.
            // These texture IDs describe the key only, not actual draws.
            let status = unsafe { case.draw.ready(&mut error) };
            ready += i32::from(status == 1);
            bad += i32::from(status < 0);
        }
        let mut queued = 0;
        counts(None, None, Some(&mut queued), None);
        if ready + bad == cases.len() as i32 && queued == 0 {
            *refused = bad;
            return ready;
        }
        if now() - start > timeout {
            return -1;
        }
        pause(50);
    }
}

const MIB: f64 = 1048576.;

fn application(run: &mut Run, cases: &mut [Case], before: u64, initial: u64) {
    let mut error = [0; 512];
    let start = now();
    let mut built = 0;
    for case in &mut *cases {
        case.program.descriptor.defer_translation = 0;
        case.first = case.program.create(&mut error);
        check!(
            run,
            case.first.is_some(),
            "app {}: {}",
            case.name.to_string_lossy(),
            message(&error)
        );
        if case.first.is_none() {
            break;
        }
        built += 1;
    }
    let (mut translations, mut compiles, mut queued, mut threads) = (0, 0, 0, 0);
    counts(
        Some(&mut translations),
        Some(&mut compiles),
        Some(&mut queued),
        Some(&mut threads),
    );
    println!(
        "app {built} PSOs in {:.1} ms, {:.1} -> {:.1} MiB, {} compiles, {queued} queued",
        now() - start,
        before as f64 / MIB,
        footprint().0 as f64 / MIB,
        compiles - initial
    );
    check!(
        run,
        compiles == initial && queued == 0,
        "unused app variants compiled"
    );
    if built > 0 {
        let start = now();
        let first = drain(&mut cases[..1], &mut 0, 60000.);
        counts(None, Some(&mut compiles), Some(&mut queued), None);
        check!(
            run,
            first == 1 && compiles == initial + 1,
            "first variant failed or compiled more than once"
        );
        println!(
            "first variant ready after {:.1} ms (50 ms polling)",
            now() - start
        );
    }
    for case in &mut cases[..built] {
        case.close();
    }
}

fn deferred(run: &mut Run, cases: &mut [Case], before: u64, t0: u64, c0: u64) {
    let n = cases.len();
    let mut error = [0; 512];
    let mut worst = 0.;
    for case in &mut *cases {
        let name = case.name.to_string_lossy();
        for dest in [&mut case.first, &mut case.second] {
            let start = now();
            let pipeline = case.program.create(&mut error);
            let dt = now() - start;
            if dt > worst {
                worst = dt;
            }
            check!(run, pipeline.is_some(), "wss {name}: {}", message(&error));
            *dest = pipeline;
        }
        check!(
            run,
            case.first.is_some() && case.second.as_ref().is_some_and(|p| p.raw() == case.raw()),
            "wss {name}: the same description made a second pipeline"
        );
    }
    let dropped = capture_cancel();
    let (mut t1, mut c1, mut q) = (0, 0, 0);
    counts(Some(&mut t1), Some(&mut c1), Some(&mut q), None);
    let started = t1 - t0;
    println!(
        "  wss: {n} pipelines made twice (slowest creation {worst:.2} ms); cancelled at once: {dropped} of {n} translations dropped, {started} started"
    );
    let limit = integer_setting(c"MFRP_COMPILE_THREADS")
        .filter(|&v| v > 0)
        .unwrap_or(1) as u32;
    let fast = worst < 50.;
    check!(
        run,
        fast,
        "wss: a deferred creation took {worst:.1} ms (it translated?)"
    );
    check!(
        run,
        q == 0
            && dropped.wrapping_add(started as u32) >= (n as u32).wrapping_sub(limit)
            && started <= u64::from(limit),
        "wss: cancel left {q} queued, dropped {dropped}, {started} translations started"
    );
    // Running translations can finish. No new translation should start.
    for w in 0..600 {
        let (mut a, mut b) = (0, 0);
        counts(Some(&mut a), None, Some(&mut q), None);
        pause(100);
        counts(Some(&mut b), None, None, None);
        if a == b && w > 20 {
            break;
        }
    }
    let (mut t2, mut c2) = (0, 0);
    counts(Some(&mut t2), Some(&mut c2), Some(&mut q), None);
    check!(
        run,
        t2 - t0 <= u64::from(limit) && q == 0,
        "wss: {} translations ran after the cancel (at most the running ones may)",
        t2 - t0
    );

    // Request all cancelled work again and poll through completion.
    let start = now();
    let mut refused = 0;
    let ready = drain(cases, &mut refused, 3600e3);
    let elapsed = now() - start;
    let (mut t3, mut c3, mut threads) = (0, 0, 0);
    counts(
        Some(&mut t3),
        Some(&mut c3),
        Some(&mut q),
        Some(&mut threads),
    );
    let variants: u32 = cases.iter().map(Case::variants).sum();
    let translated = t3 - t0;
    let compiled = c3 - c0;
    println!(
        "  wss: drained in {:.1} s: {ready} ready, {refused} refused; {translated} translations, {compiled} compiles, {variants} variants compiled, {threads} compile thread(s)",
        elapsed / 1e3
    );
    check!(run, ready >= 0, "wss: the queue did not drain");
    check!(
        run,
        translated == n as u64,
        "wss: {translated} translations for {n} distinct pipelines"
    );
    check!(
        run,
        compiled == u64::from(variants),
        "wss: {compiled} compiles for {variants} variants (a variant compiled twice)"
    );
    check!(
        run,
        threads <= limit,
        "wss: {threads} compile threads (limit {limit})"
    );
    let mut dummy = 0;
    drain(cases, &mut dummy, 60e3);
    drain(cases, &mut dummy, 60e3);
    let (mut t4, mut c4) = (0, 0);
    counts(Some(&mut t4), Some(&mut c4), None, None);
    check!(
        run,
        t4 == t3 && c4 == c3,
        "wss: draw_ready polls after the drain translated / compiled again"
    );

    let (f1, peak) = footprint();
    for case in &mut *cases {
        case.close();
    }
    let f2 = footprint().0;
    for case in &mut *cases {
        case.first = case.program.create(&mut error);
    }
    drain(cases, &mut refused, 3600e3);
    let f3 = footprint().0;
    for case in &mut *cases {
        case.close();
    }
    let f4 = footprint().0;
    let each = f1.saturating_sub(before) as f64 / MIB / n as f64;
    println!(
        "  wss: footprint {:.1} MB before, {:.1} MB with the {n} pipelines compiled ({each:.2} MB each), {:.1} MB after destroying them; round 2: {:.1} MB compiled, {:.1} MB destroyed; peak {:.1} MB",
        before as f64 / MIB,
        f1 as f64 / MIB,
        f2 as f64 / MIB,
        f3 as f64 / MIB,
        f4 as f64 / MIB,
        peak as f64 / MIB
    );
    let kept = each < 24.;
    check!(run, kept, "wss: {each:.1} MB per kept pipeline");
    let growth = f4.saturating_sub(f2) as f64 / MIB;
    let stable = growth < 16.;
    check!(
        run,
        stable,
        "wss: {growth:.1} MB more after a second create / compile / destroy round"
    );
}

pub(in crate::mfcs_test) fn storm(run: &mut Run, directory: &CStr) {
    let file = path::<1100>(directory, b"wss/cases.txt");
    let Some(list) = read(&file) else {
        println!(
            "  (skipping WindowServer pipeline creation storm: no {})",
            file.to_string_lossy()
        );
        return;
    };
    let section = Section {
        directory,
        folder: "wss",
    };
    let mut cache = Cache::default();
    let mut cases = Vec::new();
    for raw in lines(&list) {
        match Case::load(&section, &mut cache, raw) {
            Ok(case) => cases.push(case),
            Err(error) => check!(run, false, "wss {}: {error}", String::from_utf8_lossy(raw)),
        }
        if cases.len() == 160 {
            break;
        }
    }
    drop(list);
    if cases.is_empty() {
        // The capture's static AIR cache survives this early return.
        core::mem::forget(cache);
        return;
    }
    set_thread_limit(1);
    let (mut t0, mut c0, mut q, mut threads) = (0, 0, 0, 0);
    counts(
        Some(&mut t0),
        Some(&mut c0),
        Some(&mut q),
        Some(&mut threads),
    );
    let before = footprint().0;
    let app = std::env::var_os("MF_TEST_APP_CREATE").is_some();
    if app {
        application(run, &mut cases, before, c0);
    } else {
        deferred(run, &mut cases, before, t0, c0);
    }
    set_thread_limit(0);
    if app {
        // This short path also keeps the loaded AIR until process exit.
        core::mem::forget(cache);
    } else {
        run.passed += 1;
    }
}
