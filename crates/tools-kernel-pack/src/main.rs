//! Generate driver build inputs on the host. No kernel image is modified here.
#![forbid(unsafe_code)]

mod power_button;

use std::env;
use std::error::Error;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

fn build() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [command, fields @ ..] = args.as_slice() else {
        return Err("Expected kernel build command".into());
    };
    if command != "power-button" {
        return Err("Unknown kernel build command".into());
    }
    let output = match fields {
        [mode] if mode == "--inputs" => power_button::inputs(),
        [mode] if mode == "--synthetic" => power_button::synthetic(),
        [mode, image] if mode == "--reference" => {
            let input = io::read_to_string(io::stdin().lock())?;
            power_button::generate(&input, Path::new(image))?
        }
        _ => return Err("Expected --inputs, --synthetic or --reference IMAGE".into()),
    };
    let mut stdout = io::stdout().lock();
    stdout.write_all(output.as_bytes())?;
    stdout.flush()?;
    Ok(())
}

fn main() -> ExitCode {
    match build() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
