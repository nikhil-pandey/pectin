//! Encode boot arguments, plan Stage 1 transfers and emit the image for kernel/pack.py.
#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

mod boot_args;
mod layout;
mod memory;
mod radio;
mod stage1;
#[cfg(test)]
mod tests;

use boot_args::{BootArguments, SERIAL_SUFFIX, serial_slot};
use layout::ImageLayout;
use std::io::{self, Read, Write};
use std::process::ExitCode;

fn boot_arguments() -> Result<(), Box<dyn std::error::Error>> {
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

fn build() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [command, fields @ ..] = args.as_slice() else {
        return boot_arguments();
    };
    if command == "radio" {
        let mut input = Vec::new();
        io::stdin().lock().read_to_end(&mut input)?;
        let record = radio::build(fields, &input)?;
        let mut output = io::stdout().lock();
        output.write_all(&record)?;
        output.flush()?;
        return Ok(());
    }
    if matches!(command.as_str(), "memory" | "kernel") {
        let values = fields
            .iter()
            .map(|field| field.parse())
            .collect::<Result<Vec<_>, _>>()?;
        let mut output = io::stdout().lock();
        if command == "memory" {
            let plan = memory::reservations(&values)?;
            output.write_all(plan.map(u64::to_le_bytes).as_flattened())?;
        } else {
            let plan = memory::kernel(&values)?;
            output.write_all(plan.map(u64::to_le_bytes).as_flattened())?;
        }
        output.flush()?;
        return Ok(());
    }
    let [reserved, limit, length, fields @ ..] = fields else {
        return Err("Expected image command, reservation, limit and length".into());
    };
    let (requests, []) = fields.as_chunks::<5>() else {
        return Err("Expected payload name, length, destination, limit and cache flag".into());
    };
    let lengths = requests
        .iter()
        .map(|request| request[1].parse())
        .collect::<Result<Vec<_>, _>>()?;
    let layout = ImageLayout::new(reserved.parse()?, limit.parse()?, &lengths)?;
    // Validate the same transfer descriptions before either command emits bytes.
    let mut transfers = Vec::with_capacity(requests.len());
    for ([name, _, start, limit, clean], payload) in requests.iter().zip(&layout.payloads) {
        let start = start.parse()?;
        let limit = limit.parse()?;
        transfers.push(stage1::Transfer {
            name,
            start,
            limit,
            length: payload.length,
            code: payload.transfer(name, start, limit, clean.parse()?)?,
        });
    }
    let mut output = io::stdout().lock();
    match command.as_str() {
        "stage1" => {
            let inputs = io::read_to_string(io::stdin().lock())?;
            let fields = inputs
                .split_ascii_whitespace()
                .map(str::parse)
                .collect::<Result<Vec<_>, _>>()?;
            let source = stage1::source(layout.size, length.parse()?, &transfers, &fields)?;
            write!(output, "{}\0{source}", layout.size)?;
            output.flush()?;
        }
        "write" => layout.write(length.parse()?, io::stdin().lock(), output)?,
        _ => return Err("Unknown image command".into()),
    }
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
