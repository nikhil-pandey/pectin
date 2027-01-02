//! Check the [[threads_per_grid]] sources and values after real dispatches,
//! including partial threadgroups and a local size above V3D's 256 threads.

use super::{
    Fixture, KernelOptions, create_pipeline, destroy_pipeline, diagnostic, dispatch_compute, nir,
    pectin_fixture_grid,
};
use crate::compiler_ffi::Bindings;
use core::ptr::{self, NonNull};

pub(super) fn run(fixture: &Fixture) -> bool {
    let cases = [
        ([7, 1, 1], [16, 1, 1], Some([100, 1, 1]), [100, 1, 1]),
        ([7, 5, 2], [16, 8, 2], Some([100, 37, 3]), [100, 37, 3]),
        ([4, 2, 2], [16, 8, 2], Some([64, 16, 4]), [64, 16, 4]),
        ([4, 2, 1], [32, 32, 1], Some([100, 37, 1]), [100, 37, 1]),
        ([3, 2, 1], [16, 8, 2], None, [48, 16, 2]),
    ];
    let (handle, va, size) = fixture.buffer(4096, c"out");
    let mut failures = 0;
    for (kernel, stored) in [(c"grid_uint3", 3), (c"grid_uint", 1), (c"grid_ushort2", 2)] {
        let mut error = [0; 256];
        // SAFETY: The module, entry name and diagnostic storage remain live
        // throughout compilation. These kernels have no constants.
        let pipeline = NonNull::new(unsafe {
            create_pipeline(
                fixture.bitcode.as_ptr(),
                fixture.bitcode.len(),
                kernel.as_ptr(),
                KernelOptions::default(),
                error.as_mut_ptr(),
                256,
            )
        });
        let name = kernel.to_string_lossy();
        // SAFETY: The pipeline owns its immutable compute template.
        let Some(pipeline) = pipeline.filter(|p| unsafe { nir::stores_grid(*p, stored) }) else {
            println!(
                "FAIL {name}: does not store the grid {}",
                diagnostic(&error)
            );
            failures += 1;
            continue;
        };
        for (i, (groups, local, grid, want)) in cases.iter().enumerate() {
            let bindings = Bindings::output(handle, va, size);
            // SAFETY: Buffer zero and the pipeline are retained for every
            // dispatch. dispatchThreadgroups: supplies no explicit grid.
            let ok = unsafe {
                dispatch_compute(
                    pipeline.as_ptr(),
                    &bindings,
                    groups,
                    local,
                    grid.as_ref().map_or(ptr::null(), ptr::from_ref),
                    error.as_mut_ptr(),
                    256,
                )
            };
            // SAFETY: The initialized compiler keeps its scratch BO mapped.
            // No other dispatch can replace the words during this copy.
            let got = unsafe { *pectin_fixture_grid() };
            if ok == 0 || got != *want {
                println!(
                    "FAIL {name}, case {i}: {} {} {} {}",
                    got[0],
                    got[1],
                    got[2],
                    diagnostic(&error)
                );
                failures += 1;
            }
        }
        // SAFETY: This pipeline is owned by the completed dispatch loop.
        unsafe { destroy_pipeline(pipeline.as_ptr()) };
    }
    if failures == 0 {
        println!("PASS threads_per_grid with full and partial threadgroups");
    }
    failures == 0
}
