//! ACT LED wiring, initial drive, SD levels and periodic signals.
#![forbid(unsafe_code)]

use core::ffi::CStr;
use pectin_platform_firmware::{Properties, Tree};

#[cfg(test)]
mod tests;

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
#[derive(Clone, Copy, Default)]
pub(crate) enum Start {
    #[default]
    Off,
    On,
    Keep,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Config {
    pub(crate) valid: bool,
    pub(crate) active_low: bool,
    pub pin: u8,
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

// Only native effects remain after startup applies both the configured
// initial level and any default-on override.
#[repr(u8)]
#[derive(Default, Clone, Copy)]
pub(crate) enum Action {
    #[default]
    Input,
    Ready,
    Sd,
    Timer,
    Heartbeat,
    Unsupported,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Program {
    pub(crate) mask: u32,
    pub(crate) levels: [u32; 2],
    pub(crate) action: Action,
}

pub(crate) fn start(
    config: Config,
    direction: u32,
    read_data: impl FnOnce() -> u32,
    mut write: impl FnMut(u32, u32),
) -> Program {
    let Some(mask) = 1u32.checked_shl(u32::from(config.pin)) else {
        return Program::default();
    };
    if direction & mask != 0 {
        return Program::default();
    }

    // Preserve the firmware data read even for fixed initial levels. The
    // keep setting writes the sampled bit back through the shared GPIO lock.
    let high = read_data() & mask != 0;
    let levels = if config.active_low {
        [mask, 0]
    } else {
        [0, mask]
    };
    let lit = match config.start {
        Start::On => true,
        Start::Off => false,
        Start::Keep => high != config.active_low,
    };
    write(mask, levels[usize::from(lit)]);
    let action = match config.trigger {
        Trigger::None => Action::Ready,
        Trigger::On => {
            write(mask, levels[1]);
            Action::Ready
        }
        Trigger::Sd => Action::Sd,
        Trigger::Timer => Action::Timer,
        Trigger::Heartbeat => Action::Heartbeat,
        Trigger::Other => Action::Unsupported,
    };
    Program {
        mask,
        levels,
        action,
    }
}

#[repr(C)]
pub(crate) struct Load {
    pub(crate) average: u32,
    pub(crate) scale: i64,
}

struct Heartbeat {
    beat: u32,
    short_pause: u32,
    long_pause: u32,
}

// Two 70 ms pulses, one at the start of a period and one a quarter of the way in.
fn heartbeat(load: u32, scale: i64) -> Heartbeat {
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

// The IOKit thread supplies a blocking sleep and one sysctl sample for
// each heartbeat period. The fixed timer does not query the system load.
pub(crate) fn blink(
    program: Program,
    load: impl Fn() -> Load,
    write: impl Fn(u32, u32),
    sleep: impl Fn(u32),
) {
    let [off, on] = program.levels;
    let pulse = |beat, pause| {
        write(program.mask, on);
        sleep(beat);
        write(program.mask, off);
        sleep(pause);
    };
    match program.action {
        Action::Timer => loop {
            pulse(500, 500);
        },
        Action::Heartbeat => loop {
            let sample = load();
            let timing = heartbeat(sample.average, sample.scale);
            pulse(timing.beat, timing.short_pause);
            pulse(timing.beat, timing.long_pause);
        },
        _ => {}
    }
}
