// SPDX-License-Identifier: MIT
//! HDMI audio sink transitions from drivers/audio/hdmi_audio_bcm2712.cpp at 50e0de94.
#![forbid(unsafe_code)]

use super::{Registers, diagnostics};
use crate::sink::{self, LpcmRates};
use core::sync::atomic::{AtomicU32, Ordering};

pub const EDID_BYTES: usize = 512;
const READY: u32 = 1;
const INVALIDATED: u32 = 2;
const FLAGS: u32 = READY | INVALIDATED;

pub const fn ready(state: u32) -> bool {
    state & FLAGS == READY
}

pub(super) fn mark_invalid(state: &AtomicU32) -> bool {
    ready(state.fetch_or(INVALIDATED, Ordering::Release))
}

pub fn invalidate(io: &impl Registers, state: &AtomicU32) {
    if mark_invalid(state) {
        diagnostics::invalidated(io);
    }
}

pub(super) fn publish(state: &AtomicU32, previous: u32) -> bool {
    let next = (previous & !FLAGS).wrapping_add(FLAGS + 1) | READY;
    state
        .compare_exchange(previous, next, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

/// Notify the engine only after successfully publishing a new generation.
/// The initial ready bit means a sink was captured at boot, even when
/// that sink has since been invalidated.
pub fn reconnect<'a>(
    io: &impl Registers,
    state: &AtomicU32,
    port: u32,
    incoming: impl FnOnce() -> Option<&'a [u8]>,
    matches: impl FnOnce(&[u8]) -> bool,
    replace: impl FnOnce(LpcmRates),
) -> bool {
    let mut previous = state.load(Ordering::Acquire);
    if previous & READY == 0 {
        return false;
    }
    let Some(edid) = (port == io.port()).then(incoming).flatten() else {
        invalidate(io, state);
        return false;
    };
    let same = matches(edid);
    if same && ready(previous) {
        return false;
    }
    if !same {
        let rates = sink::lpcm_rates(edid);
        if rates.rates == [[0; 3]; 3] {
            invalidate(io, state);
            return false;
        }
        invalidate(io, state);
        previous = state.load(Ordering::Acquire);
        replace(rates);
    }
    if !publish(state, previous) {
        return false;
    }
    diagnostics::reconnected(io, same);
    true
}
