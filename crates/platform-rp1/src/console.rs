//! UART routing shared by Stage 1 and expansion header discovery.
//! Ported from platform/bcm2712/console.hpp at 1d1bf1e6.
#![forbid(unsafe_code)]

use core::ffi::CStr;
use pectin_platform_firmware::{Properties, Tree, property};

const DEBUG: &CStr = c"/soc@107c000000/serial@7d001000";
const HEADER: &CStr = c"/axi/pcie@1000120000/rp1/serial@30000";

#[repr(u64)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Route {
    #[default]
    Silent,
    Debug,
    Header,
}

fn destination<'a>(tree: &'a Tree<'_>) -> Option<&'a [u8]> {
    let bytes = tree.bytes()?;
    let alias = |name: &[u8]| property(bytes, b"/aliases", name);
    if let Some(console) = alias(b"console") {
        return Some(console);
    }

    // A full stdout path still has to agree with the firmware's UART alias.
    let output = tree.get(c"/chosen", c"stdout-path")?.strip_suffix(&[0])?;
    let name = output.split(|&byte| byte == b':').next()?;
    if name.is_empty() || name.len() >= 80 || name.contains(&0) {
        return None;
    }
    if name == DEBUG.to_bytes() {
        alias(b"uart10")
    } else if name == HEADER.to_bytes() {
        alias(b"uart0")
    } else if name.starts_with(b"/") {
        None
    } else {
        alias(name)
    }
}

pub(crate) fn route(tree: &Tree<'_>) -> Route {
    let Some(node) = destination(tree) else {
        return Route::Silent;
    };
    if node == HEADER.to_bytes_with_nul()
        && tree.enabled(HEADER)
        && tree.cells(HEADER, c"reg", &[0xc0, 0x4003_0000, 0, 0x100])
    {
        Route::Header
    } else if node == DEBUG.to_bytes_with_nul()
        && tree.enabled(DEBUG)
        && tree.cells(DEBUG, c"reg", &[0x7d00_1000, 0x200])
    {
        Route::Debug
    } else {
        Route::Silent
    }
}
