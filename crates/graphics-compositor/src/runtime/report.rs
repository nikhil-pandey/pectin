//! Fixed-size ASCII diagnostics used by WindowServer. Retain the same
//! prefixes, timing units and buffer limits as the original snprintf calls.
#![forbid(unsafe_code)]

use super::Failure;
use core::ffi::CStr;
use core::fmt::{self, Write};

#[repr(C)]
pub(crate) struct Report<const N: usize = 256> {
    bytes: [u8; N],
}

// Reserve the last byte for the terminator, even when a field is truncated.
struct Writer<'a>(&'a mut [u8]);

impl Write for Writer<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let count = text.len().min(self.0.len());
        let (out, remaining) = core::mem::take(&mut self.0).split_at_mut(count);
        out.copy_from_slice(&text.as_bytes()[..count]);
        self.0 = remaining;
        if count < text.len() {
            return Err(fmt::Error);
        }
        Ok(())
    }
}

impl<const N: usize> Report<N> {
    pub(crate) fn new(args: fmt::Arguments<'_>) -> Self {
        let mut bytes = [0; N];
        let _ = Writer(&mut bytes[..N - 1]).write_fmt(args);
        Self { bytes }
    }

    pub(crate) fn text(&self) -> &CStr {
        CStr::from_bytes_until_nul(&self.bytes).expect("reserved terminator")
    }
}

#[cfg(any(test, target_vendor = "apple", native_window_test))]
impl super::Statistics {
    pub(crate) fn report(&self, dead: bool) -> Report {
        let status = if dead { "OFF" } else { "on" };
        let timing = &self.timing;
        Report::new(format_args!(
            "mfws {status}: {} GPU draws ({} tris, {} hwclr) in {} jobs ({} fused), {} declined, {} failures, submit {} us (sub {} + wait {})",
            self.draws,
            self.tris,
            self.hw_clears,
            timing.batches,
            self.fused_encs,
            self.declined,
            self.failures,
            timing.total,
            timing.submission,
            timing.wait,
        ))
    }
}

impl Failure {
    pub(crate) fn report(&self, reason: &CStr) -> Report {
        let reason = reason.to_str().expect("internal ASCII diagnostic");
        if self.seconds == 0 {
            Report::new(format_args!(
                "mfws: {reason} (failure #{}, continuing after GPU reset)",
                self.number
            ))
        } else {
            Report::new(format_args!(
                "mfws: {reason} (failure #{}) - GPU path off for {} s",
                self.number, self.seconds
            ))
        }
    }
}

pub(crate) fn job_error(
    operation: &str,
    status: u32,
    draws: u32,
    width: u32,
    height: u32,
) -> Report<96> {
    Report::new(format_args!(
        "{operation} failed (kr 0x{status:x}, {draws} draws, target {width}x{height})"
    ))
}

const _: () = {
    assert!(size_of::<Report>() == 256 && align_of::<Report>() == 1);
    assert!(core::mem::offset_of!(Report, bytes) == 0);
};
