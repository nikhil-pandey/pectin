//! Card detection, voltage negotiation and recovery from sdhci_bcm2712.cpp at fb64a6e.
#![forbid(unsafe_code)]

#[repr(u8)]
#[derive(Clone, Copy)]
pub enum CardDetect {
    Absent,
    Present,
    Unknown,
}

#[repr(C)]
pub struct Detection {
    pub gpio: CardDetect,
    pub observed: CardDetect,
    pub effective: CardDetect,
}

pub fn detect(
    input: bool,
    any_high: bool,
    all_high: bool,
    pulled_up: bool,
    present_state: u32,
    enabled: bool,
) -> Detection {
    use CardDetect::*;
    // A floating low does not prove insertion. An unmapped GPIO has
    // any_high = false, all_high = true, like the initial native accumulators.
    let gpio = match (input, any_high, all_high) {
        (true, false, false) if pulled_up => Present,
        (true, true, true) => Absent,
        _ => Unknown,
    };
    const INSERTED: u32 = 1 << 16;
    const STABLE: u32 = 1 << 17;
    // The controller alone can only establish absence on the Pi 5.
    let observed = match gpio {
        Unknown if present_state & (INSERTED | STABLE) == STABLE => Absent,
        _ => gpio,
    };
    Detection {
        gpio,
        observed,
        effective: if enabled { observed } else { Unknown },
    }
}

const HIGH_CAPACITY: u32 = 1 << 30;
const LOW_VOLTAGE: u32 = 1 << 24;

#[repr(C)]
pub struct PowerRequest {
    pub argument: u32,
    pub v2: bool,
}

pub fn power_request(cmd8_ok: bool, echo: u32, allow_1v8: bool) -> PowerRequest {
    let v2 = cmd8_ok && echo & 0xfff == 0x1aa;
    let mut argument = 0x00ff_8000;
    if v2 {
        argument |= HIGH_CAPACITY | (1 << 28); // HCS and XPC
        if allow_1v8 {
            argument |= LOW_VOLTAGE; // S18R
        }
    }
    PowerRequest { argument, v2 }
}

#[repr(C)]
pub struct PowerStatus {
    pub ready: bool,
    pub no_response: bool,
    pub high_capacity: bool,
    pub switch_1v8: bool,
}

pub fn power_status(
    ocr: u32,
    v2: bool,
    allow_1v8: bool,
    attempts: u32,
    cmd55_failures: u32,
) -> PowerStatus {
    let ready = ocr & (1 << 31) != 0;
    PowerStatus {
        ready,
        no_response: !ready && !v2 && cmd55_failures == attempts,
        high_capacity: ready && ocr & HIGH_CAPACITY != 0,
        // CMD11 depends on S18A in the reply even if CMD8 did not echo.
        switch_1v8: ready && allow_1v8 && ocr & LOW_VOLTAGE != 0,
    }
}

#[repr(C)]
pub struct CardKey {
    pub cid: [u32; 4],
    pub blocks: u64,
}

#[repr(u8)]
pub enum Recovery {
    Retry,
    Recovered,
    Offline,
}

pub fn recover(attempt: u32, initialized: bool, original: CardKey, current: CardKey) -> Recovery {
    if !initialized {
        return if attempt < 5 {
            Recovery::Retry
        } else {
            Recovery::Offline
        };
    }
    // A different card belongs to card detection. Never try it again here.
    if original.cid == current.cid && original.blocks == current.blocks {
        Recovery::Recovered
    } else {
        Recovery::Offline
    }
}
