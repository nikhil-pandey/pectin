//! EDID and DisplayID decoding. The block reader verifies each checksum.

pub const HEADER: [u8; 8] = [0, 255, 255, 255, 255, 255, 255, 0];

pub fn block_count(count: u8, extension: Option<&[u8; 7]>) -> u32 {
    let mut extensions = count;
    if extensions != 0
        && let Some([2, _, 7..=255, _, tag, 0x78, override_count]) = extension
        && tag >> 5 == 7
        && tag & 31 >= 2
        && *override_count != 0
    {
        extensions = *override_count;
    }
    u32::from(extensions.min(3)) + 1
}

#[repr(C)]
pub struct Size {
    pub width: u16,
    pub height: u16,
}

#[repr(C)]
pub struct ExtensionTiming {
    pub clock_khz: u32,
    pub width: u16,
    pub h_blank: u16,
    pub h_front: u16,
    pub h_sync: u16,
    pub height: u16,
    pub v_blank: u16,
    pub v_front: u16,
    pub v_sync: u16,
    pub h_positive: bool,
    pub v_positive: bool,
    pub preferred: bool,
}

pub enum Descriptor {
    Native(Size),
    Timing(ExtensionTiming),
}

pub fn display_id(block: &[u8; 128], mut report: impl FnMut(Descriptor)) {
    if block[0] != 0x70 {
        return;
    }
    let second = block[1] >= 0x20;
    let (size_tag, timing_tag) = if second { (0x21, 0x22) } else { (1, 3) };
    let end = 5 + usize::from(block[2].min(121));
    let mut data = &block[5..end];
    while let [tag, _, length, remaining @ ..] = data {
        if *tag == 0 && *length == 0 {
            return;
        }
        let Some((section, next)) = remaining.split_at_checked(usize::from(*length)) else {
            return;
        };
        data = next;
        if *tag == size_tag
            && let [_, _, _, _, x0, x1, y0, y1, ..] = *section
        {
            let width = u16::from_le_bytes([x0, x1]);
            let height = u16::from_le_bytes([y0, y1]);
            if width != 0 && height != 0 {
                report(Descriptor::Native(Size { width, height }));
            }
        }
        if *tag != timing_tag {
            continue;
        }
        for timing in section.as_chunks::<20>().0 {
            if timing[3] & 0x10 != 0 {
                continue;
            }
            let clock = u32::from_le_bytes([timing[0], timing[1], timing[2], 0]) + 1;
            let pair = |k: usize| u16::from_le_bytes([timing[k], timing[k + 1]]);
            let count = |k| pair(k).wrapping_add(1);
            let porch = |k| (pair(k) & 0x7fff) + 1;
            report(Descriptor::Timing(ExtensionTiming {
                clock_khz: if second { clock } else { clock * 10 },
                width: count(4),
                h_blank: count(6),
                h_front: porch(8),
                h_sync: count(10),
                height: count(12),
                v_blank: count(14),
                v_front: porch(16),
                v_sync: count(18),
                h_positive: timing[9] & 0x80 != 0,
                v_positive: timing[17] & 0x80 != 0,
                preferred: timing[3] & 0x80 != 0,
            }));
        }
    }
}

#[repr(C)]
pub struct Axis {
    pub active: u16,
    pub blank: u16,
    pub front: u16,
    pub sync: u16,
    pub border: u8,
}

#[repr(C)]
pub struct DetailedTiming {
    pub clock: u16,
    pub horizontal: Axis,
    pub vertical: Axis,
    pub width: u16,
    pub height: u16,
    pub flags: u8,
}

#[inline]
pub fn detailed(bytes: &[u8; 18]) -> Option<DetailedTiming> {
    let pair = |high, low| u16::from_le_bytes([low, high]);
    let clock = pair(bytes[1], bytes[0]);
    if clock == 0 {
        return None;
    }
    let sync = bytes[11];
    Some(DetailedTiming {
        clock,
        horizontal: Axis {
            active: pair(bytes[4] >> 4, bytes[2]),
            blank: pair(bytes[4] & 15, bytes[3]),
            front: pair(sync >> 6, bytes[8]),
            sync: pair((sync >> 4) & 3, bytes[9]),
            border: bytes[15],
        },
        vertical: Axis {
            active: pair(bytes[7] >> 4, bytes[5]),
            blank: pair(bytes[7] & 15, bytes[6]),
            front: ((sync & 12) << 2 | bytes[10] >> 4).into(),
            sync: ((sync & 3) << 4 | bytes[10] & 15).into(),
            border: bytes[16],
        },
        width: pair(bytes[14] >> 4, bytes[12]),
        height: pair(bytes[14] & 15, bytes[13]),
        flags: bytes[17],
    })
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Byte {
    pub present: bool,
    pub value: u8,
}

#[repr(u8)]
#[derive(Default)]
pub enum Diagnostic {
    #[default]
    Ok = 0,
    ShortId = 7,
    ShortLegacy = 8,
    ShortForum = 9,
    UnsupportedVersion = 10,
}

#[repr(u8)]
#[derive(Default)]
pub enum Vendor {
    #[default]
    Unidentified,
    Other,
    Legacy,
    Forum,
}

#[repr(C)]
#[derive(Default)]
pub struct VendorBlock {
    pub status: Diagnostic,
    pub kind: Vendor,
    pub identifier: [Byte; 3],
    pub address: [Byte; 2],
    pub clock: Byte,
    pub version: Byte,
    pub rate: Byte,
    pub flags: Byte,
}

#[inline]
pub fn inspect_vendor(data: &[u8]) -> VendorBlock {
    let byte = |index: usize| match data.get(index) {
        Some(&value) => Byte {
            present: true,
            value,
        },
        None => Byte::default(),
    };
    let mut out = VendorBlock {
        identifier: [byte(0), byte(1), byte(2)],
        ..VendorBlock::default()
    };
    match data {
        [3, 12, 0, ..] => {
            out.kind = Vendor::Legacy;
            out.address = [byte(3), byte(4)];
            out.clock = byte(6);
            if data.len() < 5 {
                out.status = Diagnostic::ShortLegacy;
            }
        }
        [0xd8, 0x5d, 0xc4, ..] => {
            out.kind = Vendor::Forum;
            out.version = byte(3);
            out.rate = byte(4);
            out.flags = byte(5);
            if data.len() < 7 {
                out.status = Diagnostic::ShortForum;
            } else if out.version.value != 1 {
                out.status = Diagnostic::UnsupportedVersion;
            }
        }
        [_, _, _, ..] => out.kind = Vendor::Other,
        _ => out.status = Diagnostic::ShortId,
    }
    out
}
