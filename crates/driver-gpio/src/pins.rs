//! RP1 Bank 0 pin policy from drivers/gpio/pins.hpp.
#![forbid(unsafe_code)]

pub const PIN_COUNT: u32 = 28;
const PULL_UP: u32 = 1;
pub const PULL_DOWN: u32 = 2;

/// Reject a missing client, an invalid pin or a busy bit before sampling the bank.
pub fn claim_mask(pin: u32, has_client: bool, reserved: u32, used: u32) -> u32 {
    if pin >= PIN_COUNT || !has_client {
        return 0;
    }
    (1 << pin) & !(reserved | used)
}

/// Only an idle input on RIO or the null function is a candidate. The
/// caller then checks the live interrupt-enable register for this pin.
pub fn pin_available(control: u32, enabled: bool) -> bool {
    matches!(control & 31, 31 | 5) && control & 0xfff0_0000 == 0 && !enabled
}

#[repr(C)]
pub struct Mux {
    pub control: u32,
    pub pad: u32,
}

/// The caller keeps output disabled at the pad until the latch, function
/// and drive state agree. Preserve the input timing and unrelated pad bits.
pub fn mux(control: u32, pad: u32, function: u32, bias: u32, fast: bool) -> Mux {
    let pull = match bias {
        PULL_UP => 8,
        PULL_DOWN => 4,
        _ => 0,
    };
    Mux {
        control: (control & 0xfe0) | function | (1 << 28),
        pad: (pad & !0x8c) | 64 | pull | if fast { 0x31 } else { 0 },
    }
}
