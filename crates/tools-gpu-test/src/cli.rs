//! Arguments remain borrowed from argv. Preserve byte paths and the native
//! base-zero timeout conversion, including repeated options.
#![forbid(unsafe_code)]

use core::ffi::CStr;

#[derive(Debug)]
pub(crate) struct Options<'a> {
    pub offline: bool,
    pub timeout_ms: u32,
    pub air: &'a CStr,
    pub dump: Option<&'a CStr>,
}

pub(crate) fn parse<'a>(mut args: impl Iterator<Item = &'a CStr>) -> Option<Options<'a>> {
    let mut options = Options {
        offline: false,
        timeout_ms: 2000,
        air: c"air_pipeline.bin",
        dump: None,
    };
    while let Some(arg) = args.next() {
        match arg.to_bytes() {
            b"--offline" => options.offline = true,
            b"--timeout-ms" => options.timeout_ms = crate::ffi::timeout(args.next()?),
            b"--air" => options.air = args.next()?,
            b"--dump" => options.dump = Some(args.next()?),
            _ => return None,
        }
    }
    Some(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_hardware_and_paths() {
        let options = parse([].into_iter()).unwrap();
        assert!(!options.offline);
        assert_eq!(options.timeout_ms, 2000);
        assert_eq!(options.air, c"air_pipeline.bin");
        assert_eq!(options.dump, None);
    }

    #[test]
    fn native_numbers_and_repeated_options() {
        let options = parse(
            [
                c"--air",
                c"old",
                c"--timeout-ms",
                c"012",
                c"--offline",
                c"--dump",
                c"\xff",
                c"--air",
                c"new",
            ]
            .into_iter(),
        )
        .unwrap();
        assert!(options.offline);
        assert_eq!(options.air, c"new");
        assert_eq!(options.dump, Some(c"\xff"));
        assert_eq!(options.timeout_ms, 10);
        for (arg, expected) in [(c"0x10", 16), (c"9ms", 9), (c"xyz", 0), (c"-1", u32::MAX)] {
            assert_eq!(
                parse([c"--timeout-ms", arg].into_iter())
                    .unwrap()
                    .timeout_ms,
                expected
            );
        }
    }

    #[test]
    fn invalid_or_incomplete_args() {
        for arg in [c"--air", c"--dump", c"--timeout-ms", c"--help"] {
            assert!(parse([arg].into_iter()).is_none());
        }
    }
}
