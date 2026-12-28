//! SDIO commands, card information tuples and the AI backplane enumeration ROM.

const MAX_ADDRESS: u32 = 0x1ffff;

pub fn functions(r4: u32) -> u32 {
    (r4 >> 28) & 7
}

pub fn voltage(r4: u32) -> u32 {
    // No memory function. F1 and F2 and the 3.2–3.4 V OCR ranges are required.
    if r4 & (1 << 27) != 0 || functions(r4) < 2 {
        return 0;
    }
    r4 & 0x0030_0000
}

pub fn ddr50(revision: u8, uhs: u8) -> bool {
    revision & 15 == 3 && uhs & 4 != 0
}

fn argument(write: bool, function: u32, address: u32) -> Option<u32> {
    if function > 7 || address > MAX_ADDRESS {
        return None;
    }
    Some((u32::from(write) << 31) | (function << 28) | (address << 9))
}

pub fn direct(write: bool, function: u32, address: u32, value: u8, raw: bool) -> Option<u32> {
    let arg = argument(write, function, address)?;
    if !write && raw {
        return None;
    }
    Some(arg | (u32::from(raw) << 27) | if write { u32::from(value) } else { 0 })
}

pub fn extended(
    write: bool,
    function: u32,
    address: u32,
    increment: bool,
    blocks: bool,
    count: u32,
    block_size: u32,
) -> Option<u32> {
    let arg = argument(write, function, address)?;
    if !(1..=512).contains(&count) {
        return None;
    }
    let bytes = if blocks {
        if count == 512 || !(1..=2048).contains(&block_size) {
            return None;
        }
        count * block_size
    } else {
        count
    };
    if increment && bytes - 1 > MAX_ADDRESS - address {
        return None;
    }
    Some(arg | (u32::from(blocks) << 27) | (u32::from(increment) << 26) | (count & 0x1ff))
}

#[repr(C)]
#[derive(Default)]
pub struct CisInfo {
    pub vendor: u16,
    pub device: u16,
    pub block_size: u16,
    pub has_identity: bool,
}

pub fn matches(common: &CisInfo, f1: &CisInfo, f2: &CisInfo) -> bool {
    // An explicit F2 MANFID takes precedence over the common CIS identity.
    let wlan = if f2.has_identity { f2 } else { common };
    wlan.has_identity
        && wlan.vendor == 0x02d0
        && matches!(wlan.device, 0x4345 | 0xa9bf)
        && f1.block_size >= 64
        && f2.block_size >= 512
}

/// Read only the fields used by the driver. Publish them only after an END tuple.
pub fn cis(
    mut address: u32,
    function: u32,
    mut read: impl FnMut(u32) -> Option<u8>,
) -> Option<CisInfo> {
    if !(1..=MAX_ADDRESS).contains(&address) || function > 7 {
        return None;
    }
    let end = (address + 1024).min(MAX_ADDRESS + 1);
    let mut info = CisInfo::default();
    while address < end {
        let code = read(address)?;
        address += 1;
        match code {
            0xff => return Some(info),
            0 => continue,
            _ if address == end => return None,
            _ => {}
        }
        let length = u32::from(read(address)?);
        address += 1;
        if length == 0xff {
            return Some(info);
        }
        if length > end - address {
            return None;
        }
        match code {
            0x20 => {
                if length < 4 {
                    return None;
                }
                let vendor = u16::from_le_bytes([read(address)?, read(address + 1)?]);
                let device = u16::from_le_bytes([read(address + 2)?, read(address + 3)?]);
                if info.has_identity && (info.vendor != vendor || info.device != device) {
                    return None;
                }
                info.vendor = vendor;
                info.device = device;
                info.has_identity = true;
            }
            0x22 => {
                if length == 0 {
                    return None;
                }
                let kind = read(address)?;
                if kind == u8::from(function != 0) {
                    let (offset, minimum) = if function == 0 { (1, 4) } else { (12, 28) };
                    if length < minimum {
                        return None;
                    }
                    let field = address + offset;
                    let block_size = u16::from_le_bytes([read(field)?, read(field + 1)?]);
                    if block_size == 0 || (info.block_size != 0 && info.block_size != block_size) {
                        return None;
                    }
                    info.block_size = block_size;
                }
            }
            _ => {}
        }
        address += length;
    }
    None
}

#[repr(C)]
#[derive(Default)]
pub struct Core {
    pub registers: u32,
    pub wrapper: u32,
    pub revision: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Cores {
    pub arm_cr4: Core,
    pub sdio: Core,
    pub d11: [Core; 2],
    pub d11_count: u32,
}

const BASE: u32 = 0x1800_0000;
const LIMIT: u32 = 0x1900_0000;
const EROM_BYTES: u32 = 1024 * 4;

pub fn cores(found: &mut Cores, erom: u32, mut read: impl FnMut(u32) -> Option<u32>) -> Option<()> {
    if erom & 3 != 0 || !(BASE..=LIMIT - EROM_BYTES).contains(&erom) {
        return None;
    }
    let mut address = erom;
    let mut next = || {
        if address == erom + EROM_BYTES {
            return None;
        }
        let word = read(address);
        address += 4;
        word
    };
    let mut core: Option<&mut Core> = None;
    let mut wrapper = 2;
    while let Some(word) = next() {
        match word & 15 {
            15 => {
                if found.arm_cr4.registers == 0
                    || found.arm_cr4.wrapper == 0
                    || found.sdio.registers == 0
                    || found.sdio.wrapper == 0
                {
                    return None;
                }
                return Some(());
            }
            1 => {
                let descriptor = next()?;
                if descriptor & 15 != 1 {
                    return None;
                }
                core = match (word >> 8) & 0xfff {
                    0x83e => Some(&mut found.arm_cr4),
                    0x829 => Some(&mut found.sdio),
                    0x812 => {
                        let d11 = found.d11.get_mut(found.d11_count as usize)?;
                        found.d11_count += 1;
                        Some(d11)
                    }
                    _ => None,
                };
                wrapper = 2; // Slave wrapper until a master port descriptor appears.
                if let Some(component) = core.as_deref_mut() {
                    if component.registers != 0 || component.wrapper != 0 {
                        return None;
                    }
                    component.revision = descriptor >> 24;
                }
            }
            3 => wrapper = 3,
            5 | 13 => {
                let kind = (word >> 6) & 3;
                let size = (word >> 4) & 3;
                let base = word & 0xffff_f000;
                // Consume extension words even for components we don't use.
                let upper = if word & 8 != 0 { next()? } else { 0 };
                if size == 3 && next()? & 8 != 0 {
                    next()?;
                }
                if upper != 0 || size > 1 || !(BASE..LIMIT).contains(&base) {
                    continue;
                }
                if let Some(component) = core.as_deref_mut() {
                    if kind == 0 && component.registers == 0 {
                        component.registers = base;
                    }
                    if kind == wrapper && component.wrapper == 0 {
                        component.wrapper = base;
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// SDHCI clock control with timeout exponent 14 and internal clock enabled.
pub fn clock(base: u32, hz: u32) -> u32 {
    let divisor = if base <= hz {
        0
    } else {
        let twice = hz.wrapping_mul(2);
        let Some(value) = base.wrapping_add(twice).wrapping_sub(1).checked_div(twice) else {
            return 0;
        };
        value
    };
    if divisor > 1023 {
        return 0;
    }
    (14 << 16) | ((divisor & 0xff) << 8) | ((divisor & 0x300) >> 2) | 1
}

#[repr(C)]
pub struct Transfer {
    pub argument: u32,
    pub block_size: u32,
    pub blocks: u32,
    pub mode: u16,
}

pub struct Command {
    pub write: bool,
    pub function: u32,
    pub address: u32,
    pub increment: bool,
    pub blocks_mode: bool,
}

pub fn transfer(
    command: Command,
    block_size: u32,
    size: usize,
    dma_ready: bool,
) -> Option<Transfer> {
    let Command {
        write,
        function,
        address,
        increment,
        blocks_mode,
    } = command;
    let size = u32::try_from(size).ok()?;
    if size == 0 || (!blocks_mode && size > 512) {
        return None;
    }
    let block_size = if blocks_mode { block_size } else { size };
    let blocks = size.checked_div(block_size)?;
    if size != blocks * block_size || blocks > 511 {
        return None;
    }
    let count = if blocks_mode { blocks } else { block_size };
    let argument = extended(
        write,
        function,
        address,
        increment,
        blocks_mode,
        count,
        block_size,
    )?;
    let dma = dma_ready && (64..=65536).contains(&size) && size & 3 == 0;
    let mode = u16::from(dma) | (u16::from(!write) << 4) | if blocks > 1 { 0x22 } else { 0 };
    Some(Transfer {
        argument,
        block_size,
        blocks,
        mode,
    })
}
