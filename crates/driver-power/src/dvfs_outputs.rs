#![allow(unsafe_code, reason = "Inspect initialized CPU residency output bytes")]

use crate::dvfs::{self, MAX_LEVELS, OperatingPoint};
use core::mem::MaybeUninit;

// Registry bytes and bounded text outputs from cpu_dvfs_host_test.cpp at
// 93653ac9. Exercise the same caller-owned buffers as the native publishers.
#[test]
fn operating_points() {
    use crate::tests::{mhz, pi5_table};

    let mut levels = pi5_table();
    let mut points = [const { MaybeUninit::<OperatingPoint>::zeroed() }; MAX_LEVELS];
    assert!(levels.encode(&mut points));
    for (i, slot) in points.iter().take(levels.count as usize).enumerate() {
        // SAFETY: The slots start zeroed and encode writes complete u32 fields.
        let point = unsafe { slot.assume_init_ref() };
        assert_eq!(point.hz, mhz(1500 + 100 * i as u32));
        assert_eq!(point.sram_mv, 0);
    }
    // SAFETY: The two initialized u32 fields occupy all eight bytes, with
    // no padding. Check the native bytes copied to OSData, including bit 31.
    let bytes = unsafe { points[9].as_ptr().cast::<[u8; 8]>().read() };
    assert_eq!(bytes, [0, 0x18, 0x0d, 0x8f, 0, 0, 0, 0]);

    let mut reduced = pi5_table();
    reduced.collapse_to_endpoints();
    assert_eq!(levels.nearest_index(reduced.hz[1].into()), 9);
    assert!(reduced.encode(&mut points));
    // SAFETY: The second slot remains initialized across both calls.
    assert_eq!(unsafe { points[1].assume_init_ref() }.hz, mhz(2400));
    levels.hz[2] = levels.hz[1];
    assert!(!levels.encode(&mut points));
    levels.build(0, mhz(2400));
    assert!(!levels.encode(&mut points));
    levels.count = MAX_LEVELS as u32 + 1;
    assert!(!levels.encode(&mut points));
}

#[test]
fn residency_text() {
    use core::ffi::CStr;

    let table = crate::tests::pi5_table();
    let mut times = [0; MAX_LEVELS];
    times[0] = 123_456_789_012;
    times[9] = 50_000_000;
    let mut output = [MaybeUninit::new(b'x'); 256];
    table.format_time(&times, &mut output);
    // SAFETY: Every byte starts initialized and the formatter stores only bytes.
    let bytes = output.map(|slot| unsafe { slot.assume_init() });
    let text = CStr::from_bytes_until_nul(&bytes)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(text.starts_with("1500:123.4 1600:0.0 "));
    assert!(text.contains(" 2400:0.0"));

    for cap in 1..40 {
        let mut small = [MaybeUninit::new(b'x'); 40];
        let n = table.format_time(&times, &mut small[..cap]) as usize;
        assert!(n < cap);
        // SAFETY: Every byte including the untouched guard starts initialized.
        let bytes = small.map(|slot| unsafe { slot.assume_init() });
        assert_eq!(bytes[n], 0);
        assert_eq!(
            CStr::from_bytes_until_nul(&bytes).unwrap().to_bytes().len(),
            n
        );
        assert!(bytes[cap..].iter().all(|&byte| byte == b'x'));
    }
}

#[test]
fn append_decimal() {
    let mut output = [MaybeUninit::new(b'x'); 8];
    for (value, expected) in [(0, c"0"), (u64::MAX, c"1844674")] {
        let len = dvfs::append_dec(&mut output, 0, value) as usize;
        assert_eq!(len, expected.to_bytes().len());
        // SAFETY: Every byte starts initialized and the writer only stores bytes.
        let bytes = output.map(|slot| unsafe { slot.assume_init() });
        assert_eq!(&bytes[..=len], expected.to_bytes_with_nul());
    }
}
