//! The standalone provider workload runs the live SPI adapter and scripts
//! the frameworks, engine, software decoder and delivery thread in Rust.
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod engine_client;
mod framework;
mod hook;
#[path = "provider_test/session.rs"]
mod session;
use session::{engine, sand_ffi, software_session};
mod provider;
mod provider_ffi;
mod sample_abi;
#[allow(
    dead_code,
    reason = "only the CMTime layout and status are used by the provider"
)]
mod software;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Report {
    registered: u32,
    notes: u32,
    created: u32,
    destroyed: u32,
    finished: u32,
    offers: u32,
    copies: u32,
    parameters: u32,
    submissions: u32,
    emissions: u32,
    removed: u32,
    locks: u32,
    unlocks: u32,
    gives: u32,
    closes: u32,
    shown: i64,
    flags: u32,
    status: i32,
    info: u32,
    format: u32,
    width: u32,
    height: u32,
    planes: [[u8; 96]; 2],
}

const _: () = {
    assert!(size_of::<Report>() == 288 && align_of::<Report>() == 8);
    assert!(core::mem::offset_of!(Report, shown) == 64);
    assert!(core::mem::offset_of!(Report, flags) == 72);
    assert!(core::mem::offset_of!(Report, planes) == 96);
};

#[test]
fn registration_sessions_and_cropped_frames() {
    // The source is a continuous byte ramp with 96 bytes per plane. Cropping
    // starts four bytes into luma row two and interleaved chroma row one.
    let mut planes = [[0; 96]; 2];
    for (plane, rows, first) in [(0, 4, 36), (1, 2, 116)] {
        for row in 0..rows {
            for column in 0..8 {
                let offset = row * 16 + column;
                planes[plane][offset] = first + offset as u8;
            }
        }
    }
    let expected = Report {
        registered: 5,
        notes: 10, // Five registrations, two factory refusals and three starts.
        created: 3,
        destroyed: 3,
        finished: 1,
        offers: 4,
        copies: 2,
        parameters: 2,
        submissions: 2,
        emissions: 11, // One hardware frame, eight statuses and two software frames.
        removed: 1,
        locks: 3,
        unlocks: 3,
        gives: 1,
        closes: 3,
        shown: i64::MIN,
        flags: 0,
        status: 0,
        info: 0,
        format: u32::from_be_bytes(*b"xf20"),
        width: 4,
        height: 4,
        planes,
    };
    assert_eq!(provider_ffi::exercise_provider(), expected);
}
