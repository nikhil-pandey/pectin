//! Offline launcher used by the CLIF comparison. Translated from the diagnostic
//! at 4d922388. Only the installed diagnostic ever dispatches to hardware.
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod ffi;
#[path = "reference/jobs.rs"]
mod workload;

mod cli {
    use core::ffi::CStr;

    pub(crate) struct Options<'a> {
        pub offline: bool,
        pub timeout_ms: u32,
        pub air: &'a CStr,
        pub dump: Option<&'a CStr>,
    }

    pub(crate) fn parse<'a>(mut argv: impl Iterator<Item = &'a CStr>) -> Option<Options<'a>> {
        let mut opts = Options {
            offline: false,
            timeout_ms: 2000,
            air: c"air_pipeline.bin",
            dump: None,
        };
        while let Some(arg) = argv.next() {
            match arg.to_bytes() {
                b"--offline" => opts.offline = true,
                b"--dump" => opts.dump = Some(argv.next()?),
                b"--air" => opts.air = argv.next()?,
                b"--timeout-ms" => opts.timeout_ms = crate::ffi::timeout(argv.next()?),
                _ => return None,
            }
        }
        opts.offline.then_some(opts)
    }
}
