//! Direct Rust coverage of the instruction cases in tests/cpu/platform.c.

use crate::lanes::VectorOp::{self, *};
use pectin_kernel_a76::Space::{Application, KernelImage};

#[test]
fn instructions() {
    assert_eq!(VectorOp::decode(0xce00_0000), Some(XorThree));
    assert_eq!(VectorOp::decode(0xce00_8000), None);
    assert_eq!(VectorOp::decode(0xce20_0000), Some(BitClearXor));
    assert_eq!(VectorOp::decode(0xce60_8c00), Some(RotateXor));
    assert_eq!(VectorOp::decode(0xce60_a800), None);
    assert_eq!(VectorOp::decode(0xce80_fc00), Some(XorRotate));
    assert_eq!(XorThree.result([5; 2], [6; 2], [9; 2], 0), [10; 2]);
    assert_eq!(BitClearXor.result([5; 2], [6; 2], [3; 2], 0), [1; 2]);
    assert_eq!(RotateXor.result([5; 2], [1 << 63; 2], [0; 2], 0), [4; 2]);
    let mut expected = 0x1234_5678_9abc_def0u64;
    for i in 0..64 {
        let got = XorRotate.result([0x1234_5678_9abc_def1; 2], [1; 2], [0; 2], i);
        assert_eq!(got, [expected; 2]);
        expected = (expected >> 1) | ((expected & 1) << 63);
    }

    // BoringSSL sha512_block_data_order_hw encodings from platform.c.
    assert_eq!(VectorOp::decode(0xce66_80a3), Some(HashFirst));
    assert_eq!(VectorOp::decode(0xce60_8423), Some(HashSecond));
    assert_eq!(VectorOp::decode(0xcec0_8230), Some(ScheduleFirst));
    assert_eq!(VectorOp::decode(0xce67_8af0), Some(ScheduleSecond));
    assert_eq!(VectorOp::decode(0xcec0_8630), None);
    assert_eq!(VectorOp::decode(0xcec1_8230), None);
    assert_eq!(VectorOp::decode(0xce60_9000), None);
    assert_eq!(ScheduleFirst.third_register(0xcec0_8230), Some(0xcec0_8230));
    assert_eq!(XorRotate.third_register(0xce80_fc00), None);
}

const OPS: [VectorOp; 4] = [HashFirst, HashSecond, ScheduleFirst, ScheduleSecond];

#[test]
fn sha512_vectors() {
    // Results recorded on an Apple M5 Max.
    let want = [
        [0x8a30_82d3_7786_c97f, 0x1a3b_2280_dfce_9d19],
        [0xaa29_ad79_8972_771c, 0x8076_1c6d_2971_f138],
        [0x6f90_7deb_1d5c_b34d, 0x025f_4455_3941_60f3],
        [0xb783_5d61_15e3_d26d, 0x4d59_edfb_ab44_c54d],
    ];
    let d = [0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210];
    let n = [0x428a_2f98_d728_ae22, 0x7137_4491_23ef_65cd];
    let m = [0xb5c0_fbcf_ec4d_3b2f, 0xe9b5_dba5_8189_dbbc];
    for (op, expected) in OPS.into_iter().zip(want) {
        assert_eq!(op.result(n, m, d, 0), expected);
    }
}

#[cfg(all(
    target_arch = "aarch64",
    target_feature = "neon",
    target_feature = "sha3"
))]
#[test]
fn sha512_hardware() {
    use core::arch::aarch64::{
        vdupq_n_u64, vgetq_lane_u64, vsetq_lane_u64, vsha512h2q_u64, vsha512hq_u64,
        vsha512su0q_u64, vsha512su1q_u64,
    };

    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    #[target_feature(enable = "neon,sha3")]
    fn hardware(x: [u64; 2], y: [u64; 2], z: [u64; 2]) -> [[u64; 2]; 4] {
        let vector = |[low, high]: [u64; 2]| vsetq_lane_u64::<1>(high, vdupq_n_u64(low));
        let (vx, vy, vz) = (vector(x), vector(y), vector(z));
        [
            vsha512hq_u64(vx, vy, vz),
            vsha512h2q_u64(vx, vy, vz),
            vsha512su0q_u64(vx, vy),
            vsha512su1q_u64(vx, vy, vz),
        ]
        .map(|v| [vgetq_lane_u64::<0>(v), vgetq_lane_u64::<1>(v)])
    }

    for _ in 0..100_000 {
        let [x0, y0, z0, x1, y1, z1] = core::array::from_fn(|_| next());
        let (x, y, z) = ([x0, x1], [y0, y1], [z0, z1]);
        // SAFETY: The test is compiled only for AArch64 hosts with both
        // NEON and SHA3 enabled, matching the intrinsics' required features.
        #[allow(unsafe_code, reason = "call the AArch64 hardware comparison")]
        let results = unsafe { hardware(x, y, z) };
        for (op, expected) in OPS.into_iter().zip(results) {
            assert_eq!(op.result(y, z, x, 0), expected);
        }
    }
}

#[test]
fn a76_instruction() {
    assert_eq!(Application.instruction(0xd503_42df), 0xd503_42df);
    assert_eq!(KernelImage.instruction(0xd503_42df), 0xd503_42df);
    assert_eq!(Application.instruction(0xd53b_e0c3), 0xd53b_e043);
    assert_eq!(KernelImage.instruction(0xd53b_e0c3), 0xd53b_e0c3);
    assert_eq!(Application.instruction(0xd508_801f), 0xd508_801f);
    assert_eq!(KernelImage.instruction(0xd508_801f), 0xd508_831f);
    assert_eq!(KernelImage.instruction(0xd508_8228), 0xd508_831f);
    assert_eq!(KernelImage.instruction(0xd508_8668), 0xd508_871f);
    assert_eq!(KernelImage.instruction(0xd508_8748), 0xd508_8748);
}
