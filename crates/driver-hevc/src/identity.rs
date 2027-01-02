//! Structural checks on bootdev's immutable FDT. The rejection numbers and
//! node discriminants preserve Pi5HEVCReason from identity_guard.hpp at fa7c578.
#![forbid(unsafe_code)]

use crate::probe::{self, CLOCKS, CODEC, ISP, MMU2};
use pectin_platform_firmware::{Properties, Tree};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
enum Kind {
    Other,
    Root,
    Axi,
    Soc,
    Firmware,
    Clocks,
    Codec,
    Device,
}

#[derive(Clone, Copy)]
struct Node<'a> {
    kind: Kind,
    name: &'a [u8],
    keys: u32,
}

#[derive(Default)]
struct Domain {
    seen: u32,
    devices: u32,
    vc_mem: bool,
    providers: u32,
    consumers: u32,
    mmus: u32,
}

impl Domain {
    fn begin(&mut self, parent: Option<Kind>, name: &[u8]) -> Result<Kind, u32> {
        let kind = match (parent, name) {
            (None, _) => Kind::Root,
            (Some(Kind::Root), b"axi") => Kind::Axi,
            (Some(Kind::Root), b"soc@107c000000") => Kind::Soc,
            (Some(Kind::Soc), b"firmware") => Kind::Firmware,
            (Some(Kind::Firmware), b"clocks") => Kind::Clocks,
            (Some(Kind::Axi), b"codec@800000") => Kind::Codec,
            (Some(Kind::Axi), _) => Kind::Device,
            (Some(Kind::Codec), _) => return Err(75),
            _ => Kind::Other,
        };
        if kind == Kind::Device {
            let bit = match name {
                b"pisp_be@880000" => 1,
                b"iommu@5100" => 2,
                b"iommu@5200" => 4,
                b"iommu@5280" => 8,
                b"iommuc@5b00" => 16,
                b"vc_mem" if self.vc_mem => return Err(87),
                b"vc_mem" => {
                    self.vc_mem = true;
                    0
                }
                _ => 0,
            };
            if self.devices & bit != 0 {
                return Err(84);
            }
            self.devices |= bit;
        } else if kind != Kind::Other {
            let bit = 1 << kind as u8;
            if self.seen & bit != 0 {
                return Err(77);
            }
            self.seen |= bit;
        }
        Ok(kind)
    }

    fn property(
        &mut self,
        node: &mut Node<'_>,
        name: &[u8],
        value: &[u8],
        mmu: u32,
        clocks: u32,
    ) -> Result<(), u32> {
        const KEYS: &[&[u8]] = &[
            b"status",
            b"phandle",
            b"compatible",
            b"reg",
            b"reg-names",
            b"interrupts",
            b"clocks",
            b"clock-names",
            b"iommus",
            b"#address-cells",
            b"#size-cells",
            b"ranges",
            b"dma-ranges",
            b"#clock-cells",
            b"interrupt-parent",
            b"linux,phandle",
        ];
        if let Some(index) = KEYS.iter().position(|&key| key == name) {
            let bit = 1u32.wrapping_shl(index as u32);
            if node.keys & bit != 0 {
                return Err(112 | ((index as u32) << 8) | ((node.kind as u32) << 16));
            }
            node.keys |= bit;
        }
        match name {
            b"phandle" | b"linux,phandle" => {
                let handle = u32::from_be_bytes(value.try_into().map_err(|_| 117u32)?);
                if handle == mmu {
                    if node.kind != Kind::Device || node.name != b"iommu@5100" {
                        return Err(119);
                    }
                    self.mmus += u32::from(name == b"phandle");
                }
                if handle == clocks {
                    if node.kind != Kind::Clocks {
                        return Err(123);
                    }
                    self.providers += u32::from(name == b"phandle");
                } else if node.kind == Kind::Clocks {
                    return Err(125);
                }
            }
            b"iommus" => {
                if value.is_empty() || !value.len().is_multiple_of(4) {
                    return Err(128);
                }
                if value.as_chunks::<4>().0.contains(&mmu.to_be_bytes()) {
                    let isp = node.kind == Kind::Device && node.name == b"pisp_be@880000";
                    if value.len() != 4 || !(node.kind == Kind::Codec || isp) {
                        return Err(131);
                    }
                    self.consumers += 1;
                }
            }
            b"iommu-map" => {
                if !value.len().is_multiple_of(4) {
                    return Err(136);
                }
                if value.as_chunks::<4>().0.contains(&mmu.to_be_bytes()) {
                    return Err(137);
                }
            }
            b"compatible" if node.kind != Kind::Codec && value == CODEC => return Err(140),
            b"reg" if node.kind == Kind::Device => registers(node.name, value)?,
            _ => {}
        }
        Ok(())
    }

    fn finish(&self, depth: usize, at_end: bool) -> Result<(), u32> {
        if depth == 0
            && at_end
            && self.providers == 1
            && self.seen == 0x7e
            && self.devices == 31
            && self.consumers == 2
            && self.mmus == 1
        {
            return Ok(());
        }
        Err(((depth as u32) << 24)
            | (u32::from(!at_end) << 20)
            | (self.providers << 12)
            | (self.seen << 4)
            | 9)
    }
}

fn registers(name: &[u8], value: &[u8]) -> Result<(), u32> {
    // Firmware's vc_mem contains SDRAM metadata. Use its inclusive endpoint
    // check even though the ordinary AXI resources below are half-open.
    if name == b"vc_mem" {
        let Some((address, extent)) = value.split_first_chunk::<8>() else {
            return Err(147);
        };
        let start = u64::from_be_bytes(*address);
        let bytes = u32::from_be_bytes(extent.try_into().map_err(|_| 147u32)?);
        let end = start.checked_add(u64::from(bytes)).ok_or(155u32)?;
        if (start < 0x1000884000 && end >= 0x1000880000)
            || (start < 0x1000810000 && end >= 0x1000800000)
            || (start < 0x1000844000 && end >= 0x1000840000)
            || (start < 0x1000008000 && end >= 0x1000004000)
        {
            return Err(155);
        }
        return Ok(());
    }
    let (entries, extra) = value.as_chunks::<16>();
    if entries.is_empty() || !extra.is_empty() {
        return Err(98 | ((value.len() as u32) << 8));
    }
    for entry in entries {
        let Some((address, extent)) = entry.split_first_chunk::<8>() else {
            return Err(175);
        };
        let start = u64::from_be_bytes(*address);
        let bytes = u64::from_be_bytes(extent.try_into().map_err(|_| 175u32)?);
        let end = start.checked_add(bytes).ok_or(175u32)?;
        if (start < 0x1000810000 && end > 0x1000800000)
            || (start < 0x1000844000 && end > 0x1000840000)
            || (name != b"pisp_be@880000" && start < 0x1000884000 && end > 0x1000880000)
            || (name != b"iommu@5200" && start < 0x1000005280 && end > 0x1000005200)
            || (name != b"iommu@5280" && start < 0x1000005300 && end > 0x1000005280)
            || (name != b"iommu@5100" && start < 0x1000005180 && end > 0x1000005100)
            || (name != b"iommuc@5b00" && start < 0x1000005b80 && end > 0x1000005b00)
        {
            return Err(175);
        }
    }
    Ok(())
}

fn word(bytes: &mut &[u8]) -> Option<u32> {
    let (value, rest) = bytes.split_first_chunk::<4>()?;
    *bytes = rest;
    Some(u32::from_be_bytes(*value))
}

fn text(bytes: &[u8]) -> Option<&[u8]> {
    bytes.get(..bytes.iter().position(|&b| b == 0)?)
}

pub fn check(tree: &Tree<'_>, mut sibling: impl FnMut(&[u8])) -> Result<(), u32> {
    let data = tree.bytes().ok_or(25u32)?;
    if probe::observe(tree) != 4095
        || !tree.enabled(c"/soc@107c000000")
        || !tree.enabled(c"/soc@107c000000/firmware")
    {
        return Err(25);
    }
    let mmu = tree.ph(MMU2);
    let clocks = tree.ph(CLOCKS);
    if mmu == 0
        || !tree.cells(ISP, c"reg", &[16, 0x880000, 0, 0x4000])
        || tree.get(ISP, c"clock-names") != Some(b"isp_be\0")
        || !tree.cells(ISP, c"clocks", &[clocks, 7])
        || !tree.cells(ISP, c"interrupts", &[0, 72, 4])
        || tree.get(ISP, c"power-domains").is_some()
        || tree.get(ISP, c"resets").is_some()
        || tree.get(ISP, c"interrupt-parent").is_some()
        || tree.get(ISP, c"interrupts-extended").is_some()
    {
        return Err(35);
    }

    // The shared reader already checked the FDT header. Recheck all ranges
    // here so the token walk never depends on that fact for memory safety.
    let field = |offset| word(&mut data.get(offset..).ok_or(25u32)?).ok_or(25u32);
    let start = field(8)? as usize;
    let strings = field(12)? as usize;
    let end = start + field(36)? as usize;
    if strings < end {
        return Err(40);
    }
    if end & 3 != 0 {
        return Err(41);
    }
    let version = field(20)?;
    if version != 17 {
        return Err(42 | (version << 16));
    }
    let mut tokens = data.get(start..end).ok_or(25u32)?;
    let names = data
        .get(strings..strings + field(32)? as usize)
        .ok_or(25u32)?;
    let mut domain = Domain::default();
    let mut stack = [Node {
        kind: Kind::Other,
        name: &[],
        keys: 0,
    }; 16];
    let mut depth = 0usize;
    while let Some(token) = word(&mut tokens) {
        match token {
            4 => continue,
            9 => return domain.finish(depth, tokens.is_empty()),
            2 => depth = depth.checked_sub(1).ok_or(58u32)?,
            1 => {
                let parent = stack.get(depth.wrapping_sub(1)).map(|n| n.kind);
                let node = stack.get_mut(depth).ok_or(62u32)?;
                let name = text(tokens).ok_or(66u32)?;
                if depth != 0 && name.is_empty() {
                    return Err(66);
                }
                tokens = tokens
                    .get((name.len() + 1).next_multiple_of(4)..)
                    .ok_or(66u32)?;
                *node = Node {
                    kind: domain.begin(parent, name)?,
                    name,
                    keys: 0,
                };
                depth += 1;
            }
            3 => {
                let node = stack.get_mut(depth.wrapping_sub(1)).ok_or(95u32)?;
                let size = word(&mut tokens).ok_or(95u32)? as usize;
                let offset = word(&mut tokens).ok_or(95u32)? as usize;
                let value = tokens.get(..size).ok_or(98u32)?;
                if offset >= names.len() {
                    return Err(98);
                }
                let name = names
                    .get(offset..)
                    .and_then(text)
                    .filter(|s| !s.is_empty())
                    .ok_or(101u32)?;
                tokens = tokens.get(size.next_multiple_of(4)..).ok_or(98u32)?;
                if let Err(code) = domain.property(node, name, value, mmu, clocks) {
                    if code & 255 == 98 {
                        sibling(node.name);
                    }
                    return Err(code);
                }
            }
            _ => return Err(95),
        }
    }
    Err(179)
}
