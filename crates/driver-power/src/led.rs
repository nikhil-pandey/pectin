//! ACT LED wiring, initial state and load-dependent heartbeat timing.
#![forbid(unsafe_code)]

use core::ffi::CStr;
use pectin_platform_firmware::{Properties, Tree};

const NODE: &CStr = c"/leds/led-act";
const BANK: &CStr = c"/soc@107c000000/gpio@7d517c00";

#[repr(u8)]
#[derive(Default, PartialEq, Eq, Clone, Copy)]
pub(crate) enum Trigger {
    #[default]
    None,
    On,
    Sd,
    Heartbeat,
    Timer,
    Other,
}

#[repr(u8)]
#[derive(Default)]
pub(crate) enum Start {
    #[default]
    Off,
    On,
    Keep,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Config {
    pub(crate) valid: bool,
    pub(crate) active_low: bool,
    pub(crate) pin: u8,
    pub(crate) trigger: Trigger,
    pub(crate) start: Start,
}

pub(crate) fn discover(tree: Tree<'_>) -> Config {
    let Some(gpios) = tree.get(NODE, c"gpios") else {
        return Config::default();
    };
    let Some(widths) = tree.get(BANK, c"brcm,gpio-bank-widths") else {
        return Config::default();
    };
    let ([handle, pin, flags], []) = gpios.as_chunks::<4>() else {
        return Config::default();
    };
    let Some(width) = widths.first_chunk::<4>() else {
        return Config::default();
    };
    let handle = u32::from_be_bytes(*handle);
    let pin = u32::from_be_bytes(*pin);
    let flags = u32::from_be_bytes(*flags);
    if !tree.text(c"/leds", c"compatible", b"gpio-leds\0")
        || !tree.enabled(NODE)
        || !tree.enabled(BANK)
        || !tree.text(BANK, c"compatible", b"brcm,brcmstb-gpio\0")
        || handle == 0
        || handle != tree.ph(BANK)
        || pin >= u32::from_be_bytes(*width)
        || pin >= 32
        || flags > 1
    {
        return Config::default();
    }
    let trigger = match tree.get(NODE, c"linux,default-trigger") {
        None | Some(b"none\0") => Trigger::None,
        Some(b"default-on\0") => Trigger::On,
        Some(b"mmc0\0") => Trigger::Sd,
        Some(b"heartbeat\0") => Trigger::Heartbeat,
        Some(b"timer\0") => Trigger::Timer,
        _ => Trigger::Other,
    };
    let start = match tree.get(NODE, c"default-state") {
        Some(b"on\0") => Start::On,
        Some(b"keep\0") => Start::Keep,
        _ => Start::Off,
    };
    // A mismatched mmc0 alias invalidates the configuration after decoding.
    Config {
        valid: trigger != Trigger::Sd
            || tree.text(c"/aliases", c"mmc0", b"/soc@107c000000/mmc@fff000\0"),
        active_low: flags == 1,
        pin: pin as u8,
        trigger,
        start,
    }
}

pub(crate) fn initial(start: Start, active_low: bool, high: bool) -> bool {
    match start {
        Start::On => true,
        Start::Off => false,
        Start::Keep => high != active_low,
    }
}

#[repr(C)]
pub(crate) struct Heartbeat {
    pub(crate) beat: u32,
    pub(crate) short_pause: u32,
    pub(crate) long_pause: u32,
}

// Two 70 ms pulses, one at the start of a period and one a quarter of the way in.
pub(crate) fn heartbeat(load: u32, scale: i64) -> Heartbeat {
    let period = if scale <= 0 {
        1260
    } else {
        let scale = scale as u64;
        let denominator = (5 * u64::from(load)).wrapping_add(7u64.wrapping_mul(scale));
        let extra = 6720u64
            .wrapping_mul(scale)
            .checked_div(denominator)
            .unwrap_or(0);
        300u32.wrapping_add(extra as u32)
    };
    let beat = 70;
    Heartbeat {
        beat,
        short_pause: (period / 4).wrapping_sub(beat),
        long_pause: (period - period / 4).wrapping_sub(beat),
    }
}
