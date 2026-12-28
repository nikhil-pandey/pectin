//! Prepare the GPT and per-drive BOOT files for the unprivileged installer.
#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

mod boot;
mod gpt;
#[cfg(test)]
mod tests;

use std::io::{self, Read, Write};
use std::process::ExitCode;

fn render() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let template = || io::read_to_string(io::stdin().lock());
    let output = match args.as_slice() {
        [command, size] if command == "gpt" => {
            let mut ids = Vec::new();
            io::stdin().lock().read_to_end(&mut ids)?;
            gpt::partition_map(size, &ids)?
        }
        [command, root, hdmi, uart] if command == "cmdline" => {
            boot::boot_command(&template()?, root, hdmi, uart)?.into_bytes()
        }
        [command, uart, console, fan] if command == "config" => {
            boot::boot_config(&template()?, uart, console, fan)?.into_bytes()
        }
        _ => {
            return Err(
                "Expected gpt SIZE, cmdline ROOT HDMI UART or config UART CONSOLE FAN".into(),
            );
        }
    };
    let mut stdout = io::stdout().lock();
    stdout.write_all(&output)?;
    stdout.flush()?;
    Ok(())
}

fn main() -> ExitCode {
    match render() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
