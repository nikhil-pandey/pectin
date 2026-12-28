//! Build the boot argument payload and the Stage 1 serial metadata for kernel/pack.py.
#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

mod boot_args;
#[cfg(test)]
mod tests;

use boot_args::{BootArguments, SERIAL_SUFFIX, serial_slot};
use std::io::{self, Read, Write};
use std::process::ExitCode;

fn build() -> Result<(), Box<dyn std::error::Error>> {
    // The packer sends 11 little-endian words followed by the unmodified command bytes.
    let mut input = io::stdin().lock();
    let mut field = || -> io::Result<u64> {
        let mut bytes = [0; 8];
        input.read_exact(&mut bytes)?;
        Ok(u64::from_le_bytes(bytes))
    };
    let arguments = BootArguments {
        virtual_base: field()?,
        physical: field()?,
        managed: field()?,
        actual: field()?,
        reserved_end: field()?,
        framebuffer: field()?,
        stride: field()?,
        width: field()?,
        height: field()?,
        tree: field()?,
        tree_length: field()?.try_into()?,
    };
    let mut command = Vec::new();
    input.read_to_end(&mut command)?;
    let record = arguments.encode(&command)?;
    let slot = u32::try_from(serial_slot(&command)?)?;

    let mut output = io::stdout().lock();
    output.write_all(&record)?;
    output.write_all(&slot.to_le_bytes())?;
    output.write_all(SERIAL_SUFFIX)?;
    output.flush()?;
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
