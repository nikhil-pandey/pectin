//! Prepare a thin intermediate. The Metal build signs the final universal bundle.
#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

mod slice;

use std::{env, fs, process::ExitCode};

fn prepare() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(input), Some(output), None) = (args.next(), args.next(), args.next()) else {
        return Err("expected arm64 input and arm64e output".into());
    };
    let mut bytes = fs::read(input)?;
    slice::prepare_slice(&mut bytes)?;
    fs::write(output, bytes)?;
    Ok(())
}

fn main() -> ExitCode {
    match prepare() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Metal slice preparation failed: {error}");
            ExitCode::FAILURE
        }
    }
}
