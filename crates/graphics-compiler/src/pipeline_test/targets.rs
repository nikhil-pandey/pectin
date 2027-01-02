//! RG11B10Float targets, sampling and the single view available to V3D.

use super::{Fixture, diagnostic, nir};
use crate::pass::{Texture, creation::Descriptor as Pass};
use crate::pass_ffi::texture_draw;
use crate::render::target_factor;
use crate::render_ffi::Descriptor;
use core::ffi::{c_int, c_void};
use core::ptr::NonNull;
use pectin_graphics_layout::image::format::{RG11B10F, RGBA16F};

type Error = [u8; 512];

// SAFETY: mfcs.h borrows the descriptors and writes to the supplied
// diagnostic buffer. Every successful create and begin yields one handle.
unsafe extern "C" {
    fn mfrp_pipeline_create(desc: &Descriptor, error: &mut Error, capacity: usize) -> *mut c_void;
    fn mfrp_pipeline_destroy(pipeline: *mut c_void);
    fn mfrp_pass_begin(desc: &Pass, error: &mut Error, capacity: usize) -> *mut c_void;
    fn mfrp_pass_end(
        pass: *mut c_void,
        gpu_us: &mut u64,
        error: &mut Error,
        capacity: usize,
    ) -> c_int;
}

pub(super) fn run(fixture: &Fixture) -> bool {
    let mut failures = 0;
    macro_rules! check {
        ($ok:expr, $($message:tt)*) => {
            if !$ok {
                failures += 1;
                println!("FAIL line {}: {}", line!(), format_args!($($message)*));
            }
        };
    }

    let mut error = [0; 512];
    let descriptor = Descriptor::target_fixture(
        &fixture.bitcode,
        c"amplified_vertex",
        c"texture_fragment",
        92,
        [8, 9, 10],
    );
    // SAFETY: Both stages borrow the same live module and static entry names.
    let pipeline = NonNull::new(unsafe { mfrp_pipeline_create(&descriptor, &mut error, 512) });
    check!(pipeline.is_some(), "{}", diagnostic(&error));
    if let Some(pipeline) = pipeline {
        // SAFETY: Synchronous creation has published the vertex template.
        let (id, views) = unsafe { nir::amplification(pipeline) };
        check!(
            id == 0.0 && views == 1.0,
            "amplification id {id}, count {views}"
        );
        let (target, target_va, _) = fixture.buffer(64 * 64 * 4, c"target");
        let (handle, va, _) = fixture.buffer(64 * 64 * 4, c"texture");
        let desc = Pass::color_fixture(target, target_va, 92, 64, 256, 0);
        // SAFETY: The device retains the target until all pass work ends.
        let pass = unsafe { mfrp_pass_begin(&desc, &mut error, 512) };
        check!(!pass.is_null(), "{}", diagnostic(&error));
        let texture = Texture {
            pixel_format: 92,
            handle,
            va,
            width: 64,
            height: 64,
            pitch: 256,
            ..Texture::default()
        };
        // SAFETY: Only a successful begin permits drawing. The pipeline,
        // target and texture remain live through the subsequent end.
        let drawn = !pass.is_null()
            && unsafe {
                texture_draw(
                    pass,
                    pipeline.as_ptr(),
                    texture,
                    [0., 0., 64., 64., 0., 1.],
                    &mut error,
                )
            };
        check!(drawn, "draw: {}", diagnostic(&error));
        let mut us = 0;
        // SAFETY: Consume each successful begin once, including after a
        // failed draw, with an exclusive slot for the returned timing.
        let ended =
            !pass.is_null() && unsafe { mfrp_pass_end(pass, &mut us, &mut error, 512) != 0 };
        check!(ended, "pass: {}", diagnostic(&error));
        // SAFETY: All operations borrowing this pipeline have returned.
        unsafe { mfrp_pipeline_destroy(pipeline.as_ptr()) };
    }

    // A target without alpha reads it as one, including for min(As, 1 - Ad).
    check!(
        target_factor(RG11B10F, 8) == 1
            && target_factor(RG11B10F, 9) == 0
            && target_factor(RG11B10F, 10) == 0
            && target_factor(RGBA16F, 8) == 8,
        "blend factors of the target's alpha"
    );
    if failures == 0 {
        println!("PASS RG11B10Float targets and textures, and vertex amplification arguments");
    }
    failures == 0
}
