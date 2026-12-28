//! Bounded v17 firmware walk from boot_device.cpp at fa7c578.
//! Native callers handle platform properties and own the target list.
#![forbid(unsafe_code)]

use core::ffi::CStr;

// Discriminants match NodeKind in native/boot.hpp.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq)]
pub enum Node {
    Other,
    Root,
    Chosen,
    Bootloader,
    BootloaderUsb,
    Power,
    Soc,
    Hdmi0,
    Hdmi1,
    Axi,
    Dma40,
    Eth,
    Pcie2,
    Rp1,
    I2c1,
    Spi0,
    Target,
}

impl Node {
    fn child(self, name: &[u8]) -> Self {
        use Node::*;
        match (self, name) {
            (Root, b"chosen") => Chosen,
            (Chosen, b"bootloader") => Bootloader,
            (Bootloader, b"usb") => BootloaderUsb,
            (Chosen, b"power") => Power,
            (Root, b"soc@107c000000") => Soc,
            (Soc, b"hdmi@7c701400") => Hdmi0,
            (Soc, b"hdmi@7c706400") => Hdmi1,
            (Root, b"axi") => Axi,
            (Axi, b"dma@10600") => Dma40,
            (Axi, b"pcie@1000120000") => Pcie2,
            (Pcie2, b"rp1") => Rp1,
            (Rp1, b"i2c@74000") => I2c1,
            (Rp1, b"spi@50000") => Spi0,
            (I2c1 | Spi0, _) => Target,
            (_, b"ethernet@100000") => Eth,
            _ => Other,
        }
    }
}

pub enum Event<'a> {
    Property(Node, &'a CStr, &'a [u8]),
    EndTarget(Node),
}

type Error = &'static CStr;

fn read32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(*bytes.get(offset..)?.first_chunk()?))
}

fn block(bytes: &[u8], total: usize, offset: usize, size: usize) -> Result<&[u8], Error> {
    let start = read32(bytes, offset).ok_or(c"bad FDT magic")? as usize;
    let length = read32(bytes, size).ok_or(c"bad FDT magic")? as usize;
    bytes
        .get(start..total)
        .and_then(|tail| tail.get(..length))
        .ok_or(c"FDT blocks out of range")
}

pub fn walk<'a>(bytes: &'a [u8], mut visit: impl FnMut(Event<'a>)) -> Result<(), Error> {
    if bytes.len() < 40 || read32(bytes, 0) != Some(0xd00d_feed) {
        return Err(c"bad FDT magic");
    }
    let total = read32(bytes, 4).ok_or(c"bad FDT magic")? as usize;
    if total > bytes.len() || read32(bytes, 20) < Some(17) {
        return Err(c"unsupported FDT header");
    }
    if read32(bytes, 8).is_none_or(|start| start & 3 != 0) {
        return Err(c"FDT blocks out of range");
    }
    let structure = block(bytes, total, 8, 36)?;
    let strings = block(bytes, total, 12, 32)?;
    let mut nodes = [Node::Other; 16];
    let mut depth = 0;
    let mut cursor = 0;
    while let Some(token) = read32(structure, cursor) {
        cursor += 4;
        match token {
            1 => {
                let tail = structure
                    .get(cursor..)
                    .ok_or(c"unterminated FDT node name")?;
                let name =
                    CStr::from_bytes_until_nul(tail).map_err(|_| c"unterminated FDT node name")?;
                cursor += (name.to_bytes_with_nul().len() + 3) & !3;
                let node = if depth == 0 {
                    Node::Root
                } else {
                    let parent = nodes.get(depth - 1).ok_or(c"FDT nesting too deep")?;
                    parent.child(name.to_bytes())
                };
                *nodes.get_mut(depth).ok_or(c"FDT nesting too deep")? = node;
                depth += 1;
            }
            2 => {
                depth = depth.checked_sub(1).ok_or(c"unbalanced FDT node end")?;
                if depth != 0 && nodes.get(depth) == Some(&Node::Target) {
                    let parent = nodes.get(depth - 1).ok_or(c"unbalanced FDT node end")?;
                    visit(Event::EndTarget(*parent));
                }
            }
            3 => {
                let len = read32(structure, cursor).ok_or(c"truncated FDT property")? as usize;
                let offset =
                    read32(structure, cursor + 4).ok_or(c"truncated FDT property")? as usize;
                cursor += 8;
                let data = structure
                    .get(cursor..cursor + len)
                    .ok_or(c"FDT property runs past the block")?;
                if offset >= strings.len() {
                    return Err(c"FDT property name out of range");
                }
                let tail = strings
                    .get(offset..)
                    .ok_or(c"FDT property name out of range")?;
                let name = CStr::from_bytes_until_nul(tail)
                    .map_err(|_| c"unterminated FDT property name")?;
                if let Some(node) = nodes.get(..depth).and_then(|stack| stack.last()) {
                    visit(Event::Property(*node, name, data));
                }
                cursor += (len + 3) & !3;
            }
            4 => continue,
            9 if depth == 0 => return Ok(()),
            9 => return Err(c"FDT ends inside a node"),
            _ => return Err(c"unknown FDT token"),
        }
    }
    Err(c"FDT has no end token")
}
