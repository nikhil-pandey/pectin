//! Assemble the Apple DeviceTree and its Stage 1 property index for kernel/pack.py.
#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

mod board;
mod nvram;
mod stage1;
mod tree;
mod usb;

use board::Configuration;
use std::io::{self, Read, Write};
use std::process::ExitCode;
use tree::{DeviceTree, serial_device_offset};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// The packer supplies little-endian numbers, then length-prefixed byte strings.
// Borrow all variable fields from the request so a bad length cannot cause a large allocation.
fn field<'a>(input: &mut &'a [u8]) -> Result<&'a [u8]> {
    let mut length = [0; 4];
    input.read_exact(&mut length)?;
    let size = u32::from_le_bytes(length);
    input
        .split_off(..size as usize)
        .ok_or_else(|| "Truncated tree field".into())
}

fn build() -> Result<ExitCode> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let identity = match args.as_slice() {
        [] => None, // Full property index for fixed-seed comparisons.
        [command] if command == "stage1" => None,
        [command, dynamic, guard] if command == "stage1" => Some(stage1::Identity {
            dynamic_ram: dynamic.parse()?,
            panic_guard: guard.parse()?,
        }),
        _ => return Err("Expected stage1 with optional dynamic RAM flag and panic guard".into()),
    };
    let mut request = Vec::new();
    io::stdin().lock().read_to_end(&mut request)?;
    let mut input = request.as_slice();
    let mut number = || -> Result<u64> {
        let mut word = [0; 8];
        input.read_exact(&mut word)?;
        Ok(u64::from_le_bytes(word))
    };
    let config = Configuration {
        physical: number()?,
        dram_size: number()?,
        managed: number()?,
        panic_address: number()?,
        panic_size: number()?.try_into()?,
        trust_address: number()?,
        trust_size: number()?,
        framebuffer: number()?,
        framebuffer_size: number()?,
        ramdisk_address: number()?,
        ramdisk_size: number()?,
        frame_address: number()?,
        uart_address: number()?,
        frequency: number()?.try_into()?,
        keep_rtc: number()? != 0,
        hevc: number()? != 0,
        wifi: number()? != 0,
        seed: field(&mut input)?.try_into()?,
        policy: field(&mut input)?,
        product: field(&mut input)?,
        soc: field(&mut input)?,
        boot_uuid: field(&mut input)?,
        bluetooth: field(&mut input)?.try_into()?,
        wifi_firmware: field(&mut input)?,
    };
    let mut tree = DeviceTree::parse(input)?;
    tree.resolve_placeholders()?;
    let removed_util = config.apply(&mut tree)?;
    let (blob, index) = tree.serialize_indexed()?;
    let location = index
        .get("/device-tree/defaults/serial-device")
        .ok_or("Missing serial-device")?;
    let serial = serial_device_offset(&blob, *location)?;

    let mut output = io::stdout().lock();
    output.write_all(&u32::try_from(blob.len())?.to_le_bytes())?;
    if args.is_empty() {
        output.write_all(&u32::try_from(serial)?.to_le_bytes())?;
    }
    output.write_all(&[u8::from(removed_util)])?;
    output.write_all(&blob)?;
    if args.is_empty() {
        for (path, (offset, size)) in index {
            output.write_all(&u32::try_from(offset)?.to_le_bytes())?;
            output.write_all(&u32::try_from(size)?.to_le_bytes())?;
            output.write_all(path.as_bytes())?;
            output.write_all(&[0])?;
        }
    } else {
        let mut fields = Vec::new();
        let plan = stage1::fields(&blob, &index, serial, &config, identity, &mut fields);
        for field in fields {
            output.write_all(&field.to_le_bytes())?;
        }
        if let Err(error) = plan {
            // Only a completed validation step can authorize a diagnostic
            // write. I/O and generation failures never return this status.
            output.flush()?;
            eprintln!("{error}");
            return Ok(ExitCode::from(2));
        }
    }
    output.flush()?;
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match build() {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
