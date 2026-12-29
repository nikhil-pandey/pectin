//! Stage 1 patch locations from kernel/pack.py at 3e0a65b.

use crate::{board::Configuration, tree::Locations};

pub struct Identity {
    pub dynamic_ram: bool,
    pub panic_guard: u64,
}

fn property(index: &Locations, path: &str) -> Result<(usize, usize), String> {
    index
        .get(path)
        .copied()
        .ok_or_else(|| format!("Missing device tree property {path}"))
}

/// Append only whole groups. The packer writes the intermediate tree after
/// validating the reservations, before checking the clocks and OTP identity.
pub fn fields(
    blob: &[u8],
    index: &Locations,
    serial: usize,
    config: &Configuration<'_>,
    identity: Option<Identity>,
    out: &mut Vec<u64>,
) -> Result<(), String> {
    for &(offset, size) in index.values() {
        if !offset.is_multiple_of(4) || offset > blob.len() || size > blob.len() - offset {
            return Err("Invalid device tree property offset".into());
        }
    }
    let (usb, size) = property(index, "/device-tree/arm-io/pcie/ranges")?;
    if size != 28 || blob[usb + 12..usb + 28] != [0; 16] {
        return Err("Invalid USB bridge range reservation".into());
    }
    let (uart, size) = property(index, "/device-tree/arm-io/uart0/reg")?;
    if size != 16 {
        return Err("Invalid PL011 register layout".into());
    }
    let (fdt, size) = property(index, "/device-tree/chosen/firmware-fdt")?;
    if size != 16 || blob[fdt..fdt + 16] != [0; 16] {
        return Err("Invalid firmware device tree reservation".into());
    }
    // serial is the checked property name offset. All other patches write values.
    out.extend([usb, uart, serial, fdt].map(|offset| offset as u64));

    let fixed = |path: &str, width| {
        let (offset, size) = property(index, path)?;
        if size != width {
            return Err(format!(
                "Invalid device tree property size for {path}: {size}"
            ));
        }
        Ok(offset as u64)
    };
    // Stage 1 copies the measured CNTFRQ_EL0 into all nine properties,
    // including when the stock armstub leaves the counter at 54 MHz.
    let mut clocks = [0; 9];
    clocks[0] = fixed("/device-tree/clock-frequency", 4)?;
    for cpu in 0..4 {
        let node = format!("/device-tree/cpus/cpu{cpu}");
        clocks[1 + cpu * 2] = fixed(&format!("{node}/timebase-frequency"), 8)?;
        clocks[2 + cpu * 2] = fixed(&format!("{node}/fixed-frequency"), 8)?;
    }
    out.push(config.frequency.into());
    out.extend(clocks);

    if let Some(identity) = identity {
        let (serial, serial_size) = property(index, "/device-tree/serial-number")?;
        let (mlb, mlb_size) = property(index, "/device-tree/mlb-serial-number")?;
        if serial_size < 17 || mlb_size < 18 {
            return Err("Invalid OTP serial number reservations".into());
        }
        out.extend([
            u64::from(identity.dynamic_ram),
            config.framebuffer_size,
            config.panic_size.into(),
            identity.panic_guard,
            serial as u64,
            mlb as u64,
            fixed("/device-tree/chosen/unique-chip-id", 8)?,
            fixed("/device-tree/chosen/die-id", 8)?,
            fixed("/device-tree/chosen/chip-id", 4)?,
            fixed("/device-tree/chosen/board-id", 4)?,
            fixed("/device-tree/chosen/dram-size", 8)?,
            fixed("/device-tree/memory/reg", 16)?,
            fixed("/device-tree/pram/reg", 16)?,
            fixed("/device-tree/chosen/memory-map/Framebuffer", 16)?,
            fixed("/device-tree/chosen/random-seed", 256)?,
        ]);
    }
    Ok(())
}
