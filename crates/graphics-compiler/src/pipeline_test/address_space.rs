//! Infer bindings from pointer types when air.address_space is absent.

use super::nir::{self, Access};
use super::{Fixture, diagnostic};
use core::ffi::{CStr, c_void};
use core::ptr::NonNull;
use pectin_graphics_air::compiler::{Info, Stage, Varyings};

fn translate(fixture: &Fixture, name: &CStr, error: &mut [u8]) -> (*mut c_void, Info) {
    // SAFETY: The device and module are retained throughout translation.
    // The caller releases each returned NIR root after reading it.
    unsafe {
        Stage::translate_module(
            fixture.device.as_ptr(),
            &fixture.bitcode,
            name,
            false,
            &mut Varyings::default(),
            error,
        )
    }
}

pub(super) fn run(fixture: &Fixture) -> bool {
    let mut failures = 0;
    for (name, buffers, threadgroup, want) in [
        (
            c"space_fragment",
            0x3,
            0,
            Access {
                ubo: [1, 1],
                ..Access::default()
            },
        ),
        (
            c"space_kernel",
            0x3,
            1,
            Access {
                ubo: [0, 1],
                ssbo_store: 1,
                shared_store: 1,
            },
        ),
    ] {
        let mut error = [0; 256];
        let (shader, info) = translate(fixture, name, &mut error);
        let access = NonNull::new(shader)
            // SAFETY: No pass mutates the owned translation during inspection.
            .map(|shader| unsafe { nir::count_access(shader) })
            .unwrap_or_default();
        if shader.is_null()
            || info.buffer_mask() != buffers
            || info.threadgroup_mask() != threadgroup
            || access != want
        {
            println!(
                "FAIL {}: buffers 0x{:x}, threadgroup 0x{:x}, loads {} {}, stores {}, threadgroup stores {} {}",
                name.to_string_lossy(),
                info.buffer_mask(),
                info.threadgroup_mask(),
                access.ubo[0],
                access.ubo[1],
                access.ssbo_store,
                access.shared_store,
                diagnostic(&error)
            );
            failures += 1;
        }
        // SAFETY: ralloc_free accepts null or the returned, now idle NIR root.
        unsafe { nir::ralloc_free(shader) };
    }
    let mut error = [0; 256];
    let (none, _) = translate(fixture, c"space_none", &mut error);
    let message = diagnostic(&error);
    if !none.is_null() || !message.contains("unsupported buffer address space 0") {
        println!(
            "FAIL space_none: {}",
            if none.is_null() { &message } else { "accepted" }
        );
        // SAFETY: An unexpectedly accepted shader has no remaining users.
        unsafe { nir::ralloc_free(none) };
        failures += 1;
    }
    if failures == 0 {
        println!("PASS buffers without air.address_space are bound by their pointer type");
    }
    failures == 0
}
