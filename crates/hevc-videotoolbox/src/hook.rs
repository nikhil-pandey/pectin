//! The Metal plug-in must leave WindowServer alone and never load VideoToolbox.
#![forbid(unsafe_code)]

use core::ffi::CStr;

pub(crate) fn install_in(program: Option<&CStr>) -> bool {
    program != Some(c"WindowServer")
}

pub(crate) fn is_videotoolbox(path: &CStr) -> bool {
    path.to_bytes()
        .ends_with(b"/VideoToolbox.framework/Versions/A/VideoToolbox")
}
