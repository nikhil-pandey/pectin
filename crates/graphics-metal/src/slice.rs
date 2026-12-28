//! Convert the zero-based arm64 link to arm64e. Wire layouts follow the macOS SDK's
//! mach-o/loader.h, mach/machine.h and mach-o/fixup-chains.h, as in
//! graphics/metal/packaging/slice.hpp at fa7c578. All records are little endian.
#![forbid(unsafe_code)]

use std::ops::Range;

type Result<T> = std::result::Result<T, &'static str>;
const OUTSIDE: &str = "range outside containing record";
const MH_MAGIC_64: u32 = 0xfeed_facf;
const MH_BUNDLE: u32 = 8;
const CPU_TYPE_ARM64: u32 = 0x0100_000c;
const CPU_SUBTYPE_ARM64E: u32 = 2;
const CPU_SUBTYPE_PTRAUTH_ABI: u32 = 0x8000_0000;
const LC_SEGMENT_64: u32 = 0x19;
const LC_DYLD_CHAINED_FIXUPS: u32 = 0x8000_0034;
const DYLD_CHAINED_PTR_64: u16 = 2;
const DYLD_CHAINED_PTR_ARM64E_USERLAND24: u16 = 12;
const DYLD_CHAINED_PTR_START_MULTI: u16 = 0x8000;
const DYLD_CHAINED_PTR_START_NONE: u16 = 0xffff;

pub(crate) struct Segment {
    pub vmaddr: u64,
    pub fileoff: u64,
    pub filesize: u64,
}

// Keep file-relative ranges so a write cannot alias a borrowed command or page table.
fn region(parent: Range<usize>, offset: usize, length: usize) -> Result<Range<usize>> {
    if offset > parent.len() || length > parent.len() - offset {
        return Err(OUTSIDE);
    }
    let start = parent.start + offset;
    Ok(start..start + length)
}

fn read<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N]> {
    let field = bytes.get(offset..).and_then(|tail| tail.first_chunk());
    field.copied().ok_or(OUTSIDE)
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(read(bytes, offset)?))
}

pub(crate) fn adapt_page(page: &mut [u8], mut offset: usize, imports: u32) -> Result<()> {
    loop {
        let word = u64::from_le_bytes(read(page, offset)?);
        let next = (word >> 51) & 0xfff;
        if !offset.is_multiple_of(8) || !next.is_multiple_of(2) {
            return Err("chain requires an eight-byte stride");
        }
        // The 64-bit source chain advances in four-byte units. The destination uses eight.
        let mut output = (next / 2) << 51;
        if word >> 63 != 0 {
            let ordinal = word & 0xff_ffff;
            let addend = (word >> 24) & 0xff;
            if (word >> 32) & 0x7_ffff != 0 || ordinal >= u64::from(imports) {
                return Err("invalid Metal import");
            }
            output |= (1 << 62) | (addend << 32) | ordinal;
        } else {
            let target = word & ((1 << 36) - 1);
            let high8 = (word >> 36) & 0xff;
            if (word >> 44) & 0x7f != 0 {
                return Err("invalid Metal rebase");
            }
            output |= (high8 << 43) | target;
        }
        page[offset..offset + 8].copy_from_slice(&output.to_le_bytes());
        if next == 0 {
            return Ok(());
        }
        offset += next as usize * 4;
    }
}

pub(crate) fn adapt_segment(
    file: &mut [u8],
    segment: Segment,
    record: Range<usize>,
    imports: u32,
) -> Result<()> {
    // dyld_chained_starts_in_segment ends with a variable-length page_start table.
    let header = &file[region(record.clone(), 0, 22)?];
    if u64::from_le_bytes(read(header, 8)?) != segment.vmaddr {
        return Err("chain starts in wrong segment");
    }
    if u16::from_le_bytes(read(header, 6)?) != DYLD_CHAINED_PTR_64 {
        return Err("unexpected link pointer format");
    }
    let page_size = u16::from_le_bytes(read(header, 4)?) as usize;
    if !matches!(page_size, 4096 | 16384) {
        return Err("unknown dyld page size");
    }
    let count = u16::from_le_bytes(read(header, 20)?) as usize;
    let offsets = region(record.clone(), 22, count * 2)?;
    let contents = region(
        0..file.len(),
        usize::try_from(segment.fileoff).map_err(|_| OUTSIDE)?,
        usize::try_from(segment.filesize).map_err(|_| OUTSIDE)?,
    )?;
    for i in 0..count {
        let first = u16::from_le_bytes(read(&file[offsets.clone()], i * 2)?);
        if first == DYLD_CHAINED_PTR_START_NONE {
            continue;
        }
        if first & DYLD_CHAINED_PTR_START_MULTI != 0 {
            return Err("multiple chains in a Metal page");
        }
        let base = i * page_size;
        if base >= contents.len() {
            return Err("chain starts outside file-backed segment");
        }
        let end = (base + page_size).min(contents.len());
        adapt_page(
            &mut file[contents.clone()][base..end],
            first.into(),
            imports,
        )?;
    }
    file[record][6..8].copy_from_slice(&DYLD_CHAINED_PTR_ARM64E_USERLAND24.to_le_bytes());
    Ok(())
}

pub(crate) fn prepare_slice(file: &mut [u8]) -> Result<()> {
    let header = file.get(..32).ok_or(OUTSIDE)?;
    if u32_at(header, 0)? != MH_MAGIC_64
        || u32_at(header, 4)? != CPU_TYPE_ARM64
        || u32_at(header, 8)? != 0
        || u32_at(header, 12)? != MH_BUNDLE
    {
        return Err("expected the arm64 Metal bundle");
    }
    let mut commands = &file[region(0..file.len(), 32, u32_at(header, 20)? as usize)?];
    let mut segments = Vec::new();
    let mut fixups = 0..0;
    for _ in 0..u32_at(header, 16)? {
        let kind = u32_at(commands, 0)?;
        let size = u32_at(commands, 4)? as usize;
        if size < 8 || !size.is_multiple_of(8) {
            return Err("invalid load command");
        }
        let (payload, rest) = commands.split_at_checked(size).ok_or(OUTSIDE)?;
        match kind {
            LC_SEGMENT_64 => {
                let segment = payload.get(..72).ok_or(OUTSIDE)?;
                segments.push(Segment {
                    vmaddr: u64::from_le_bytes(read(segment, 24)?),
                    fileoff: u64::from_le_bytes(read(segment, 40)?),
                    filesize: u64::from_le_bytes(read(segment, 48)?),
                });
            }
            LC_DYLD_CHAINED_FIXUPS => {
                if !fixups.is_empty() {
                    return Err("duplicate chained fixups");
                }
                fixups = region(
                    0..file.len(),
                    u32_at(payload, 8)? as usize,
                    u32_at(payload, 12)? as usize,
                )?;
            }
            _ => {}
        }
        commands = rest;
    }
    if !commands.is_empty() || segments.first().map(|s| s.vmaddr) != Some(0) {
        return Err("expected a zero-based link");
    }

    let info = file[fixups.clone()].get(..28).ok_or(OUTSIDE)?;
    let start = u32_at(info, 4)? as usize;
    let end = u32_at(info, 8)? as usize;
    let imports = u32_at(info, 16)?;
    if u32_at(info, 0)? != 0 || start < info.len() || start >= end {
        return Err("unexpected chained fixups header");
    }
    let starts = region(fixups, start, end - start)?;
    if u32_at(&file[starts.clone()], 0)? as usize != segments.len() {
        return Err("chain index differs from segment list");
    }
    let index = region(starts.clone(), 4, segments.len() * 4)?;
    for (i, segment) in segments.into_iter().enumerate() {
        let pos = u32_at(&file[index.clone()], i * 4)? as usize;
        if pos == 0 {
            continue;
        }
        if pos < 4 + index.len() {
            return Err("overlapping chain index");
        }
        let size = u32_at(&file[starts.clone()], pos)? as usize;
        let record = region(starts.clone(), pos, size)?;
        adapt_segment(file, segment, record, imports)?;
    }
    file[8..12].copy_from_slice(&(CPU_SUBTYPE_ARM64E | CPU_SUBTYPE_PTRAUTH_ABI).to_le_bytes());
    Ok(())
}
