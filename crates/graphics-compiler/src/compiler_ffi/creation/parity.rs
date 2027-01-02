//! Compare both constant input layouts to AIR's packed function constant table.
use super::*;

pub(crate) fn constants() {
    for raw in [false, true] {
        for trial in 0..=130 {
            let mut set = [0_u64; 2];
            match trial {
                0..128 => set[trial / 64] = 1 << (trial % 64),
                128 => set = [u64::MAX; 2],
                129 => set = [0xa55a_a55a_5aa5_5aa5; 2],
                _ => {}
            }
            let width = if raw { 16 } else { 4 };
            let mut values = [0_u8; 128 * 16];
            let mut actual = [0xab; 2064];
            let mut expected = [0; 2064];
            for i in 0..128 {
                if set[i / 64] & (1 << (i % 64)) == 0 {
                    continue;
                }
                expected[i / 8] |= 1 << (i % 8);
                for k in 0..width {
                    values[i * width + k] = (i * 7 + k) as u8;
                    expected[16 + i * 16 + k] = values[i * width + k];
                }
            }
            let any = set != [0, 0];
            let ptr = if any {
                values.as_ptr()
            } else {
                expected.fill(0xab);
                core::ptr::null()
            };
            // SAFETY: Each selected row has width initialized bytes. The
            // empty mask never dereferences the null table.
            let packed = unsafe { pack_constants(set, ptr, raw) };
            assert_eq!(packed.is_some(), any);
            if let Some(table) = packed {
                // SAFETY: pack initializes all bytes, including unselected
                // rows and scalar tails. Constants contains no padding.
                actual = unsafe { core::mem::transmute::<Constants, [u8; 2064]>(table) };
            }
            assert_eq!(actual, expected);
        }
    }
}
