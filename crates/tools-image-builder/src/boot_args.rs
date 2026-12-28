//! 26B131 ARM boot_args from kernel/image.py. Stage 1 may replace RAM and video in place.

const COMMAND_OFFSET: usize = 0x6c;
const COMMAND_SIZE: usize = 1024;
pub const SERIAL_SUFFIX: &[u8] = b" serial=3";

pub struct BootArguments {
    pub virtual_base: u64,
    pub physical: u64,
    pub managed: u64,
    pub actual: u64,
    pub reserved_end: u64,
    pub framebuffer: u64,
    pub stride: u64,
    pub width: u64,
    pub height: u64,
    pub tree: u64,
    pub tree_length: u32,
}

fn option_names(command: &[u8]) -> impl Iterator<Item = &[u8]> {
    // Python bytes.split() includes vertical tab among the ASCII separators.
    command
        .split(|&byte| matches!(byte, b' ' | b'\t'..=b'\r'))
        .filter_map(|option| option.split(|&byte| byte == b'=').next())
}

fn check_integrity_options(command: &[u8]) -> Result<(), &'static str> {
    for mut name in option_names(command) {
        while let Some(rest) = name.strip_prefix(b"-") {
            name = rest;
        }
        let name = name.to_ascii_lowercase();
        if name == b"amfi" || name.starts_with(b"amfi_") {
            return Err(
                "Remove AMFI overrides from the installation profile to preserve signature enforcement",
            );
        }
    }
    Ok(())
}

/// Offset of the command terminator that Stage 1 can extend at boot.
pub fn serial_slot(command: &[u8]) -> Result<usize, &'static str> {
    if option_names(command).any(|name| name == b"serial") {
        return Err("Select the serial console in BOOT/cmdline.txt");
    }
    if command.len() >= COMMAND_SIZE - SERIAL_SUFFIX.len() {
        return Err("No room for the serial console in the kernel command line");
    }
    Ok(COMMAND_OFFSET + command.len())
}

impl BootArguments {
    pub fn encode(&self, command: &[u8]) -> Result<[u8; 4096], &'static str> {
        check_integrity_options(command)?;
        if command.len() >= COMMAND_SIZE || command.contains(&0) {
            return Err("Expected at most 1023 command bytes without embedded NUL");
        }
        if self.managed > self.actual || self.tree < self.physical {
            return Err("Inconsistent memory description");
        }
        let tree_address = self
            .virtual_base
            .checked_add(self.tree - self.physical)
            .ok_or("argument out of range")?;

        let mut record = [0; 4096];
        record[..2].copy_from_slice(&2u16.to_le_bytes());
        record[2..4].copy_from_slice(&2u16.to_le_bytes());
        let memory_and_video = [
            self.virtual_base,
            self.physical,
            self.managed,
            self.reserved_end,
            self.framebuffer,
            1, // graphics mode
            self.stride,
            self.width,
            self.height,
            32, // bits per pixel
        ];
        record[8..88].copy_from_slice(memory_and_video.map(u64::to_le_bytes).as_flattened());
        record[0x60..0x68].copy_from_slice(&tree_address.to_le_bytes());
        record[0x68..COMMAND_OFFSET].copy_from_slice(&self.tree_length.to_le_bytes());
        record[COMMAND_OFFSET..COMMAND_OFFSET + command.len()].copy_from_slice(command);
        // memSizeActual includes the panic region and must match /chosen dram-size.
        record[0x478..0x480].copy_from_slice(&self.actual.to_le_bytes());
        Ok(record)
    }
}
