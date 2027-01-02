// SPDX-License-Identifier: MIT
//! Boot sink generation and invalidation from link/notifications.rs and
//! link/diagnostics.rs at 8f19ba29. Shared by audio and the display mode setter.
#![forbid(unsafe_code)]

use core::ffi::CStr;
use core::sync::atomic::{AtomicU32, Ordering};

pub(crate) const READY: u32 = 1;
const INVALIDATED: u32 = 2;
pub(crate) const FLAGS: u32 = READY | INVALIDATED;

pub const fn ready(state: u32) -> bool {
    state & FLAGS == READY
}

pub(crate) fn mark_invalid(state: &AtomicU32) -> bool {
    ready(state.fetch_or(INVALIDATED, Ordering::Release))
}

// Only the first invalidation of a ready generation reads the captured port.
// Log the same port to IOLog first and then to the UART.
pub fn invalidate(
    state: &AtomicU32,
    port: impl FnOnce() -> u32,
    mut log: impl FnMut(bool, &'static CStr, u32),
) {
    if mark_invalid(state) {
        let format = c"[pectin:audio] display hot-plug invalidated the HDMI%u link\n";
        let port = port();
        log(false, format, port);
        log(true, format, port);
    }
}
