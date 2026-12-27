//! Decoder method selectors and replies for the V3D user client.

// drivers/gpu/v3d_service.cpp and media/hevc/src/hevc_uapi.h.
pub const CREATE_BO: u32 = 2;
pub const FREE_BO: u32 = 3;
pub const CACHE_SYNC: u32 = 7;
pub const QUERY: u32 = 32;
pub const OPEN: u32 = 33;
pub const SUBMIT: u32 = 34;
pub const WAIT: u32 = 35;
pub const CLOSE: u32 = 36;
pub const VERSION: u32 = 1;

// IOKit/IOReturn.h, checked against the SDK by the native parity workload on macOS.
const NO_RESOURCES: u32 = 0xe000_02be;
const BUSY: u32 = 0xe000_02d5;
const TIMEOUT: u32 = 0xe000_02d6;
const NO_SPACE: u32 = 0xe000_02db;
const ABORTED: u32 = 0xe000_02eb;

#[repr(u32)]
pub enum Submission {
    Ok,
    Busy,
    Failed,
}

pub fn submission(status: i32, count: u32) -> Submission {
    match status as u32 {
        0 if count == 1 => Submission::Ok,
        BUSY | NO_RESOURCES | NO_SPACE => Submission::Busy,
        _ => Submission::Failed,
    }
}

const PENDING: u32 = 0;
const DEAD: u32 = 4;

// A timed-out wait is distinct from a completed job reporting MH_TIMEOUT.
// Only a valid reply updates the caller's optional duration.
pub fn completion(status: i32, count: u32, [state, micros]: [u64; 2]) -> (u32, Option<u32>) {
    match status as u32 {
        TIMEOUT | ABORTED => (PENDING, None),
        0 if count != 0 && state <= u64::from(DEAD) => {
            let duration = if count > 1 { micros as u32 } else { 0 };
            (state as u32, Some(duration))
        }
        _ => (DEAD, None),
    }
}
