//! Compare resource use, nested control flow and complete workgroup graphs
//! before V3D optimization. Based on test_coarsen_nir.c at 0a16c0d1.
use super::{analysis, passes::Ops};
use crate::compiler::Usage;
use crate::sampling_nir::fixture::{
    pectin_fixture_clone, pectin_fixture_device,
    workgroup::{Scenario, control},
};
use core::ffi::c_void;
use pectin_graphics_v3d::compiler::OfflineDevice;

type Ptr = *mut c_void;

// SAFETY: Each original reference routine takes an idle private Mesa
// shader. The native pass storage borrows the clone only until job_free.
unsafe extern "C" {
    fn pectin_reference_scan(shader: Ptr) -> Usage;
    fn pectin_reference_uneven(shader: Ptr) -> bool;
    fn pectin_reference_coarsen(shader: Ptr, size: &[u32; 3]) -> bool;
    fn pectin_fixture_job(shader: Ptr) -> Ptr;
    fn pectin_fixture_job_free(job: Ptr);
}

fn compare(scenario: Scenario, variant: u32, size: [u32; 3]) -> usize {
    let original = scenario.shader(variant);
    // SAFETY: Clone the complete template before either transformation.
    let port = unsafe { pectin_fixture_clone(original.nir) };
    let a = original.shader(None);
    let b = port.shader(None);
    // SAFETY: Both roots are live. Scanning reads the original inputs,
    // and each divergence analysis owns a separate disposable clone.
    let (expected, before, usage, after) = unsafe {
        let expected = pectin_reference_scan(a);
        let (usage, after) = analysis::observe(b);
        (expected, pectin_reference_uneven(a), usage, after)
    };
    // Derived equality compares every declared field, excluding tail padding.
    assert_eq!(
        expected, usage,
        "resource scan {scenario:?} variant={variant}"
    );
    assert_eq!(
        before, after,
        "loop divergence {scenario:?} variant={variant}"
    );

    // SAFETY: No inspection handles remain. The two transformations edit
    // disjoint shaders, even on rejection. Drop the cursor before copying
    // both serialized graphs, including any edits made before a failure.
    let (before, after) = unsafe {
        let before = pectin_reference_coarsen(a, &size);
        let job = pectin_fixture_job(b);
        let after = Ops::fixture().coarsen_graph(job, &size, |pass| Ops::cleanup(b, pass));
        pectin_fixture_job_free(job);
        (before, after)
    };
    let expected = original.serialize(None);
    let actual = port.serialize(None);
    assert!(
        before == after && expected == actual,
        "coarsen mismatch {scenario:?} variant={variant} group={size:?} status={before}/{after} bytes={}/{}",
        expected.len(),
        actual.len()
    );
    expected.len()
}

fn check_control(flags: u32) {
    let fixture = control(flags);
    let shader = fixture.shader(None);
    // SAFETY: Both resource scans borrow this template read-only. Only
    // private clones are changed by the independent divergence analyses.
    let (expected, usage, uneven, reference) = unsafe {
        let expected = pectin_reference_scan(shader);
        let (usage, uneven) = analysis::observe(shader);
        (expected, usage, uneven, pectin_reference_uneven(shader))
    };
    assert!(
        expected.bar_in_loop == usage.bar_in_loop
            && expected.bar_if_phi == usage.bar_if_phi
            && usage.bar_in_loop == (flags & 6 != 0)
            && usage.bar_if_phi == (flags & 2 != 0)
            && uneven == (flags & 1 != 0)
            && uneven == reference,
        "nested control mismatch flags={flags}"
    );
}

// SAFETY: Sole process entry point for this offline shader workload.
#[unsafe(export_name = "main")]
extern "C" fn run() -> i32 {
    // SAFETY: The process exclusively owns the global device storage
    // through the final shader release.
    let Some(device) = (unsafe { OfflineDevice::open(pectin_fixture_device()) }) else {
        return 1;
    };
    for flags in 0..8 {
        check_control(flags);
    }
    let sizes = [
        [0, 1, 1],
        [256, 1, 1],
        [257, 1, 1],
        [20, 20, 1],
        [32, 16, 1],
        [17, 8, 4],
        [16, 16, 3],
        [19, 9, 5],
        [32, 32, 1],
        [1025, 1, 1],
    ];
    let mut count = 0;
    let mut bytes = 0;
    for (variant, size) in sizes.into_iter().enumerate() {
        for scenario in Scenario::ALL {
            bytes += compare(scenario, variant as u32, size);
            count += 1;
        }
    }
    drop(device);
    println!("Workgroup coarsening matched {count} shaders ({bytes} bytes)");
    0
}
