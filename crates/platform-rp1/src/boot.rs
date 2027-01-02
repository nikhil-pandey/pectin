//! Bounded console selection before the MMU is enabled.
//! Ported from kernel/shim/console.cpp at 1d1bf1e6.
#[cfg(test)]
pub(crate) mod tests;

use crate::console::{Route, route};
use pectin_platform_firmware::{FDT_MAX, Properties, Tree};

// Stage 1 receives the route in x0 and the request bits in x1.
#[derive(Debug, Default, Eq, PartialEq)]
#[repr(C)]
pub(crate) struct Boot {
    pub(crate) route: Route,
    pub(crate) requests: u64,
}

const _: () = {
    assert!(size_of::<Boot>() == 16 && core::mem::offset_of!(Boot, requests) == 8);
};

const VERBOSE_UART: u64 = 1;
const TEXT_VIDEO: u64 = 2;

fn options(tree: &Tree<'_>) -> Option<Boot> {
    let args = tree.get(c"/chosen", c"bootargs")?.strip_suffix(&[0])?;
    if args.contains(&0) {
        return None;
    }
    // A UART alias alone does not request serial output. Only forward the
    // console modes understood by Stage 1, never arbitrary firmware tokens.
    let selected = route(tree);
    let mut serial = false;
    let mut quiet = false;
    let mut text = false;
    for token in args.split(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n')) {
        match token {
            b"console=serial0,115200" => serial = true,
            b"console=ttyAMA10,115200" if selected == Route::Debug => serial = true,
            b"console=ttyAMA0,115200" if selected == Route::Header => serial = true,
            b"quiet" => quiet = true,
            b"-v" => text = true,
            _ => {}
        }
    }
    let route = if serial { selected } else { Route::Silent };
    // serial=3 switches XNU away from video. A text boot can use the early
    // UART transmitter but must leave the kernel console on the display.
    let requests = if text {
        TEXT_VIDEO
    } else if route != Route::Silent && !quiet {
        VERBOSE_UART
    } else {
        0
    };
    Some(Boot { route, requests })
}

/// # Safety
/// A non-null, aligned firmware address below the monitor must point to an
/// initialized FDT header and the declared tree up to the checked limit.
/// The firmware must leave those bytes immutable through this call.
#[allow(
    unsafe_code,
    reason = "borrow the bootloader's bounded FDT before the MMU"
)]
pub(crate) unsafe fn inspect(data: *const u8, limit: usize) -> Boot {
    let room = limit.saturating_sub(data.addr());
    if data.is_null() || !data.addr().is_multiple_of(8) || room < 40 {
        return Boot::default();
    }
    // SAFETY: The size field is at byte four of the aligned 40-byte header.
    let size = unsafe { u32::from_be(data.add(4).cast::<u32>().read()) } as usize;
    if size > room || !(40..=FDT_MAX).contains(&size) {
        return Boot::default();
    }
    // SAFETY: The checked tree ends at or before the monitor and fits the
    // firmware reader's bound. Neither the tree nor any property escapes.
    let bytes = unsafe { core::slice::from_raw_parts(data, size) };
    Tree::from_bytes(bytes)
        .as_ref()
        .and_then(options)
        .unwrap_or_default()
}
