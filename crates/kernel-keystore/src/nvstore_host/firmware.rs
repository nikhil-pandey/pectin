//! Only the synthetic firmware responses enter the host identity cache.
use super::{env, log, sscanf};
use crate::identity::{BOARD_OTP, BoardKeys};
use core::ffi::{c_char, c_int};
use pectin_platform_mailbox_channel::Simulated;

// SAFETY: Darwin stdlib.h declares the serial parser with an optional end pointer.
unsafe extern "C" {
    fn strtoull(input: *const c_char, end: *mut *mut c_char, base: c_int) -> u64;
}

fn reply(words: &mut [u32]) -> bool {
    words[4] = 0x8000_0000 | words[3];
    match words[2] {
        0x10003 => {
            let mut mac = [0x2c_u32, 0xcf, 0x67, 0x6e, 0x16, 0xc1];
            if let Some(address) = env(c"MAC") {
                let [a, b, c, d, e, f] = &mut mac;
                // SAFETY: Each %x receives its own writable unsigned word.
                unsafe {
                    sscanf(
                        address.as_ptr(),
                        c"%x:%x:%x:%x:%x:%x".as_ptr(),
                        a,
                        b,
                        c,
                        d,
                        e,
                        f,
                    )
                };
            }
            let [a, b, c, d, e, f] = mac.map(|x| x as u8);
            words[5] = u32::from_le_bytes([a, b, c, d]);
            words[6] = u32::from_le_bytes([e, f, 0, 0]);
        }
        0x10002 => words[5] = 0xd04170,
        0x10004 => {
            let serial = env(c"SERIAL").map_or(0x10000000fb95848f, |s| {
                // SAFETY: The input is terminated and the end pointer is optional.
                unsafe { strtoull(s.as_ptr(), core::ptr::null_mut(), 16) }
            });
            words[5] = serial as u32;
            words[6] = (serial >> 32) as u32;
        }
        0x30081 => {
            if let Some(hex) = env(c"OTP_KEY").filter(|s| s.to_bytes().len() == 64) {
                for index in 0..32 {
                    let mut value = 0_u32;
                    // SAFETY: Every offset begins a terminated suffix with at least two bytes.
                    if unsafe { sscanf(hex.as_ptr().add(2 * index), c"%2x".as_ptr(), &mut value) }
                        != 1
                    {
                        words[4] = 0;
                        break;
                    }
                    words[7 + index / 4] |= (value & 255) << (8 * (index % 4));
                }
            }
        }
        _ => panic!("unexpected board property"),
    }
    true
}

fn identity() -> &'static BoardKeys {
    let collect = |input: &mut crate::identity::HardwareInputs| {
        let channel = Simulated::new(reply).expect_immediate_reply();
        crate::board::collect(
            input,
            &channel,
            &mut 0,
            || env(c"NO_MBOX").is_none(),
            |_| false,
        );
    };
    // SAFETY: The first call runs during single-threaded service initialization.
    // All string arguments point at static literals in the identity reporter.
    unsafe { crate::ffi::identity::initialize(collect, |format, args| log(format, args)) }
}

// SAFETY: The C++ keystore::init returns the permanent BoardKeys by const reference.
#[unsafe(export_name = "_ZN6pectin8keystore4initEv")]
extern "C" fn init() -> &'static BoardKeys {
    identity()
}

pub(super) fn report_identity() {
    let keys = identity();
    let source = match keys.source {
        BOARD_OTP => "board-otp",
        1 => "board-identity",
        _ => "unavailable",
    };
    let [a, b, c, d, ..] = keys.uid_key;
    std::println!("uid[0..3]={a:02x}{b:02x}{c:02x}{d:02x} source={source}");
}
