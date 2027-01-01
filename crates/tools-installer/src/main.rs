//! Extract verified media payloads and plan the unprivileged installer's drive layout.
#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

mod boot;
mod downloads;
mod gpt;
mod plan;
mod products;
mod restore;
mod sha256;
mod source_key;
#[cfg(test)]
mod tests;
mod xart;

use std::io::{self, Read, Write};
use std::process::ExitCode;

fn check_build(build: &str) -> io::Result<()> {
    if build.is_empty() || !build.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err(io::Error::other("invalid macOS build"));
    }
    Ok(())
}

fn intel_apps(mode: &str) -> io::Result<bool> {
    match mode {
        "arm" => Ok(false),
        "intel" => Ok(true),
        _ => Err(io::Error::other("expected arm or intel")),
    }
}

fn render() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let template = || io::read_to_string(io::stdin().lock());
    let output = match args.as_slice() {
        [command, root, build, mode] if command == "source-key" => {
            source_key::fingerprint(root, build, mode)?.into_bytes()
        }
        [command, mode] if command == "downloads" => {
            downloads::plan(&template()?, intel_apps(mode)?)?.into_bytes()
        }
        [command, build, runtime, aot] if command == "receipt" => {
            let mut directory = Vec::new();
            io::stdin().lock().read_to_end(&mut directory)?;
            products::receipt(&directory, build, [runtime, aot])?.into_bytes()
        }
        [command, kind] if command == "im4p" => {
            let mut member = Vec::new();
            io::stdin().lock().read_to_end(&mut member)?;
            return write_output(restore::payload(&member, kind.as_bytes())?);
        }
        [command, size] if command == "gpt" => {
            let mut ids = Vec::new();
            io::stdin().lock().read_to_end(&mut ids)?;
            gpt::partition_map(size, &ids)?
        }
        [command] if command == "xart" => {
            let mut checkpoints = Vec::new();
            io::stdin().lock().read_to_end(&mut checkpoints)?;
            xart::updates(&mut checkpoints)?
        }
        [command] if command == "extents" => plan::extents(&template()?)?.into_bytes(),
        [command, boot, backup] if command == "writes" => {
            plan::writes(&template()?, boot.parse()?, backup.parse()?)?.into_bytes()
        }
        [command, root, hdmi, uart] if command == "cmdline" => {
            boot::boot_command(&template()?, root, hdmi, uart)?.into_bytes()
        }
        [command, uart, console, fan] if command == "config" => {
            boot::boot_config(&template()?, uart, console, fan)?.into_bytes()
        }
        _ => {
            return Err(
                "Expected source-key ROOT BUILD MODE, downloads MODE, receipt BUILD RUNTIME AOT, im4p KIND, gpt SIZE, xart, extents, writes BOOT_OFFSET BACKUP_OFFSET, cmdline ROOT HDMI UART or config UART CONSOLE FAN".into(),
            );
        }
    };
    write_output(&output)
}

fn write_output(output: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let mut stdout = io::stdout().lock();
    stdout.write_all(output)?;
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
