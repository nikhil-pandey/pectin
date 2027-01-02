//! Per-draw configuration, value specialization, cache and priority checks
//! from tests/graphics/test_config.c at 64784422.

mod priority;

use super::{
    Descriptor, Fixture, diagnostic, mfrp_pipeline_create, mfrp_pipeline_destroy, nir, variant,
};
use crate::pass_ffi::ConfigState;
use crate::render_ffi::variants::fixture::Configuration;
use core::ffi::{c_char, c_int, c_void};
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_v3d::compiler::{AirCache, write_cache_behind};

type Ptr = *mut c_void;

// SAFETY: The compiler borrows the terminated directory name synchronously.
// unistd.h accepts an unsigned microsecond count for each call to usleep.
unsafe extern "C" {
    fn mfcs_set_shader_cache_dir(dir: *const c_char) -> c_int;
    safe fn usleep(microseconds: u32) -> c_int;
}

fn written(fixture: &Fixture) -> bool {
    let mut last = [0; 32];
    last[0] = 1;
    let cache = AirCache::fixture(fixture.device.as_ptr(), &last);
    // SAFETY: The retained device and digest outlive every read. The writer
    // copies the marker after all earlier entries on the same serial queue.
    unsafe { cache.write(last.as_ptr(), last.len()) };
    for _ in 0..1000 {
        // SAFETY: Poll the same live cache and free each successful read.
        if unsafe { cache.read() }.is_some() {
            return true;
        }
        usleep(10_000);
    }
    false
}

#[repr(C)]
#[derive(Default)]
struct Values {
    on: f32,
    gap: [u8; 12],
    half: u16,
    gap2: [u8; 2],
    byte: u8,
    gap3: [u8; 11],
    vector: [f32; 4],
}

const _: () = {
    assert!(size_of::<Values>() == 48 && offset_of!(Values, on) == 0);
    assert!(offset_of!(Values, half) == 16 && offset_of!(Values, byte) == 20);
    assert!(offset_of!(Values, vector) == 32);
};

fn wait_done(owner: &Configuration) -> bool {
    for _ in 0..5000 {
        if !owner.variants().1 {
            return true;
        }
        usleep(1000);
    }
    false
}

fn check_values(fixture: &Fixture) -> Result<(), &'static str> {
    let mut error = [0; 256];
    let mut desc = Descriptor::target_fixture(
        &fixture.bitcode,
        c"config_vertex",
        c"values_fragment",
        115,
        None,
    );
    desc.defer_translation = 1;
    // SAFETY: This fixture retains the module and both static stage names.
    let pipeline = unsafe { mfrp_pipeline_create(&desc, error.as_mut_ptr(), error.len()) };
    if pipeline.is_null() {
        return Err("no pipeline");
    }
    // SAFETY: The creator retains the pipeline throughout translation,
    // all key observations and all outstanding asynchronous work.
    let owner = unsafe { Configuration::retained(pipeline) };
    if !owner.ensure(&mut error) {
        return Err("no pipeline");
    }
    let general = owner.predicted_key().ok_or("no pipeline")?;
    let mut state = ConfigState::new(pipeline);
    if owner.counts(&state).0 != 7 {
        return Err("the places it reads");
    }
    let mut off = Values {
        half: 0x3c00,
        byte: 1,
        vector: [5.; 4],
        ..Values::default()
    };
    let on = Values {
        on: 1.,
        half: 0x4000,
        vector: [5., 5., 0., 5.],
        ..Values::default()
    };
    state.values(true);

    let cases = [
        (&off, true, 48, 0, 0.5),
        (&off, false, 48, 0, 0.5),
        (&on, false, 48, 1, -1.),
        (&off, false, 17, 2, -1.),
    ];
    for (i, (values, inline, size, loads, red)) in cases.into_iter().enumerate() {
        state.bind(ptr::from_ref(values).cast(), size, inline);
        let mut key = general;
        // SAFETY: Both 48-byte records are initialized, including gaps. The
        // short case lends 17 bytes, ending in the middle of the half.
        if !unsafe { owner.specialize_key(&state, &mut key) } {
            return Err("nothing known");
        }
        // SAFETY: Read and free the owned fragment before its frame expires.
        let rest = unsafe { owner.fragment(&key, None, |s| nir::inspect_fragment(s, true)) };
        if rest.loads != loads || rest.red != red {
            eprintln!("case {i}: {} loads, red {}", rest.loads, rest.red);
            return Err("what is left of the function");
        }
    }

    let mut made = 0;
    for i in 0..40 {
        let values = if i & 1 != 0 { &on } else { &off };
        state.bind(ptr::from_ref(values).cast(), 48, false);
        // SAFETY: Selection copies the specialized key before returning.
        let selected = !unsafe { owner.select(&state, &general) }.is_null();
        if i < 14 && selected {
            return Err("a version for a draw that came only a few times");
        }
        if i >= 16 && !selected {
            return Err("no version for a repeated draw");
        }
        made += u32::from(selected);
        if i >= 13 && !wait_done(&owner) {
            return Err("a compile that does not end");
        }
    }
    if owner.counts(&state).1 != 2 || made < 24 {
        return Err("one version for each kind of draw");
    }
    state.values(false);
    // SAFETY: The last draw's complete buffer remains bound and readable.
    if !unsafe { owner.select(&state, &general) }.is_null() {
        return Err("a version that was not asked for");
    }
    state.values(true);
    for i in 0_u16..400 {
        off.half = 0x3c01 + i % 50;
        off.vector = [3, 5, 7, 11].map(|d| f32::from(i % d == 0));
        off.on = f32::from(i % 13 == 0);
        off.byte = (i % 2) as u8;
        state.bind(ptr::from_ref(&off).cast(), 48, false);
        // SAFETY: No asynchronous work retains this buffer after selection.
        unsafe { owner.select(&state, &general) };
    }
    if owner.counts(&state).1 > 16 || !wait_done(&owner) {
        return Err("too many versions");
    }
    // SAFETY: The pipeline has no unfinished jobs or outstanding borrows.
    unsafe { mfrp_pipeline_destroy(pipeline) };
    Ok(())
}

pub(super) fn run(fixture: &Fixture) -> bool {
    let mut error = [0; 256];
    let mut desc = Descriptor::target_fixture(
        &fixture.bitcode,
        c"config_vertex",
        c"config_fragment",
        115,
        None,
    );
    desc.fs_config = 1;
    // SAFETY: The module and named stages stay live for every round.
    let pipeline = unsafe { mfrp_pipeline_create(&desc, error.as_mut_ptr(), error.len()) };
    if pipeline.is_null() {
        eprintln!("configured pipeline failed: {}", diagnostic(&error));
        return false;
    }
    // SAFETY: Synchronous creation has published both stages. No other
    // consumer touches the saved template during the cache checks.
    let owner = unsafe { Configuration::retained(pipeline) };
    let cases = [
        (4, [0, 4, 4, 0], 0, 0, 0.5),
        (4, [1, 4, 3, 0], 0, 0, 0.25),
        (4, [2, 4, 3, 0], 0, 1, -1.),
        (4, [1, 9, 0, 0], 0, 0, 0.75),
        (1, [1, 0, 0, 0], 1, 1, 0.),
        (0, [0; 4], 2, 1, 0.),
    ];
    write_cache_behind();
    for round in 0..3 {
        // SAFETY: The directory is a static NUL-terminated relative path.
        if round == 1 && unsafe { mfcs_set_shader_cache_dir(c"config-cache".as_ptr()) } == 0 {
            eprintln!("no cache directory");
            return false;
        }
        if round == 2 && !written(fixture) {
            eprintln!("the cache is not written");
            return false;
        }
        for (i, (size, bytes, config, values, red)) in cases.into_iter().enumerate() {
            let mut state = ConfigState::new(pipeline);
            state.configure(size, bytes);
            let key = owner.config_key(&state);
            // SAFETY: Temporarily remove the template for a stored nonempty
            // configuration. The shader is validated and freed before restore.
            let rest = unsafe {
                owner.fragment(&key, Some(round == 2 && size != 0), |s| {
                    nir::inspect_fragment(s, false)
                })
            };
            // SAFETY: Both requests use the same restored pipeline and key.
            let first = unsafe { variant(pipeline, &key, &mut error) };
            if rest.config != config || rest.values != values || (config == 0 && rest.red != red)
                || first.is_null()
                // SAFETY: The previously returned variant is still retained.
                || unsafe { variant(pipeline, &key, &mut error) } != first
            {
                eprintln!(
                    "round {round}, configuration {i}: {} + {} loads, red {}: {}",
                    rest.config,
                    rest.values,
                    rest.red,
                    diagnostic(&error)
                );
                return false;
            }
        }
    }
    let variants = owner.variants().0;
    if variants != cases.len() {
        eprintln!("{variants} variants");
        return false;
    }
    // SAFETY: The previous requests have finished all synchronous compiles.
    unsafe { mfrp_pipeline_destroy(pipeline) };
    println!(
        "PASS one shader for each configuration, without the cases it does not use, also from disk"
    );

    if let Err(why) = check_values(fixture) {
        eprintln!("values: {why}");
        return false;
    }
    println!(
        "PASS a large shader gets a version for the zeros and ones in its buffers, without a draw waiting for it"
    );

    desc.defer_translation = 1;
    // SAFETY: The same module and stage names remain live.
    let pipeline = unsafe { mfrp_pipeline_create(&desc, error.as_mut_ptr(), error.len()) };
    let owner = if pipeline.is_null() {
        None
    } else {
        // SAFETY: Retain the creator's reference until the worker publishes completion.
        Some(unsafe { Configuration::retained(pipeline) })
    };
    let Some(owner) = owner.filter(|owner| owner.ensure(&mut error) && owner.variants().0 == 0)
    else {
        eprintln!(
            "deferred configured pipeline failed: {}",
            diagnostic(&error)
        );
        return false;
    };
    println!("PASS nothing is compiled before a draw gives its configuration");
    // SAFETY: The already translated pipeline is otherwise idle. The
    // detached utility worker publishes completion before returning here.
    if !unsafe { priority::check(pipeline, &owner, &mut error) } {
        return false;
    }
    // SAFETY: Only the creator's reference remains after the priority check.
    unsafe { mfrp_pipeline_destroy(pipeline) };
    println!("PASS a compile thread gets a waiting draw's priority, and only for that long");
    true
}
