//! Offline Metal library reader from tools/graphics/metallib.py at 3b4a9627.
//! The original format notes credit YuAo/MetalLibraryArchive (MIT) and
//! observations of the macOS 27.2.1 system libraries.
#![forbid(unsafe_code)]

mod digest;

use std::env;
use std::error::Error;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn bytes<const N: usize>(data: &[u8], offset: usize) -> Result<[u8; N]> {
    data.get(offset..)
        .and_then(|rest| rest.first_chunk())
        .copied()
        .ok_or_else(|| "truncated Metal library field".into())
}

fn region(data: &[u8], start: usize, size: usize) -> Result<&[u8]> {
    data.get(start..)
        .and_then(|rest| rest.get(..size))
        .ok_or_else(|| "truncated Metal library record".into())
}

struct Slice {
    cpu: u32,
    subtype: u32,
    offset: usize,
    size: usize,
}

fn slices(data: &[u8]) -> Result<Vec<Slice>> {
    let stride = match u32::from_be_bytes(bytes(data, 0)?) {
        0xcafe_babe => 20,
        0xcafe_babf => 32,
        _ => return Ok(Vec::new()),
    };
    let count = u32::from_be_bytes(bytes(data, 4)?) as usize;
    let mut slices = Vec::new();
    for index in 0..count {
        let entry = region(data, 8 + index * stride, stride)?;
        let (offset, size) = if stride == 32 {
            (
                u64::from_be_bytes(bytes(entry, 8)?),
                u64::from_be_bytes(bytes(entry, 16)?),
            )
        } else {
            (
                u32::from_be_bytes(bytes(entry, 8)?).into(),
                u32::from_be_bytes(bytes(entry, 12)?).into(),
            )
        };
        slices.push(Slice {
            cpu: u32::from_be_bytes(bytes(entry, 0)?),
            subtype: u32::from_be_bytes(bytes(entry, 4)?),
            offset: offset.try_into()?,
            size: size.try_into()?,
        });
    }
    Ok(slices)
}

// Preserve the original command's Python bytes representation for the magic.
fn magic(data: &[u8]) -> String {
    let quote = if data.contains(&b'\'') && !data.contains(&b'"') {
        '"'
    } else {
        '\''
    };
    let mut value = format!("b{quote}");
    for &byte in data {
        if matches!(byte, b'\'' | b'"') && char::from(byte) != quote {
            value.push(char::from(byte));
        } else {
            value.extend(std::ascii::escape_default(byte).map(char::from));
        }
    }
    value.push(quote);
    value
}

fn library(data: &[u8]) -> Result<&[u8]> {
    if data.starts_with(b"MTLB") {
        return Ok(data);
    }
    for slice in slices(data)? {
        let end = slice.offset.saturating_add(slice.size).min(data.len());
        if let Some(blob) = data.get(slice.offset..end)
            && blob.starts_with(b"MTLB")
        {
            return Ok(blob);
        }
    }
    Err("no MTLB archive found (Mach-O GPU binaries are not handled here)".into())
}

#[derive(Default)]
struct Function<'a> {
    name: Option<&'a str>,
    kind: Option<u8>,
    hash: Option<&'a [u8]>,
    offset: Option<u64>,
    size: Option<u64>,
    version: [u16; 4],
}

impl<'a> Function<'a> {
    fn parse(mut tags: &'a [u8]) -> Result<Self> {
        let mut function = Self::default();
        while !tags.is_empty() {
            let tag = bytes::<4>(tags, 0)?;
            if &tag == b"ENDT" {
                break;
            }
            let size = usize::from(u16::from_le_bytes(bytes(tags, 4)?));
            let payload = region(tags, 6, size)?;
            match &tag {
                b"NAME" => function.name = Some(str::from_utf8(payload)?.trim_end_matches('\0')),
                b"TYPE" => function.kind = Some(bytes::<1>(payload, 0)?[0]),
                b"HASH" => function.hash = Some(payload),
                b"MDSZ" => function.size = Some(u64::from_le_bytes(bytes(payload, 0)?)),
                b"OFFT" => function.offset = Some(u64::from_le_bytes(bytes(payload, 16)?)),
                b"VERS" => {
                    for (i, word) in function.version.iter_mut().enumerate() {
                        *word = u16::from_le_bytes(bytes(payload, i * 2)?);
                    }
                }
                _ => {}
            }
            tags = &tags[6 + size..];
        }
        Ok(function)
    }

    fn label(&self) -> String {
        const KINDS: [&str; 9] = [
            "vertex",
            "fragment",
            "kernel",
            "unqualified",
            "visible",
            "extern",
            "intersection",
            "mesh",
            "object",
        ];
        match self.kind {
            Some(kind) => KINDS
                .get(usize::from(kind))
                .map_or_else(|| kind.to_string(), |s| s.to_string()),
            None => "None".into(),
        }
    }

    fn bitcode(&self, blob: &'a [u8], base: u64) -> Result<&'a [u8]> {
        let offset = self.offset.ok_or("missing OFFT")?;
        let size = self.size.ok_or("missing MDSZ")?;
        let start = base.checked_add(offset).ok_or("invalid bitcode offset")?;
        let code = region(blob, start.try_into()?, size.try_into()?)?;
        if let Some(hash) = self.hash {
            let expected: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
            if digest::sha256(code)? != expected {
                return Err(
                    format!("bitcode hash mismatch for {}", self.name.unwrap_or("None")).into(),
                );
            }
        }
        Ok(code)
    }
}

fn functions(blob: &[u8]) -> Result<Vec<Function<'_>>> {
    let offset = usize::try_from(u64::from_le_bytes(bytes(blob, 0x18)?))?;
    let count = u32::from_le_bytes(bytes(blob, offset)?);
    let mut entries = &blob[offset + 4..];
    let mut functions = Vec::new();
    for _ in 0..count {
        let size = u32::from_le_bytes(bytes(entries, 0)?) as usize;
        let tags = region(
            entries,
            4,
            size.checked_sub(4).ok_or("invalid function size")?,
        )?;
        functions.push(Function::parse(tags)?);
        entries = &entries[size..];
    }
    Ok(functions)
}

fn run() -> Result<ExitCode> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [command, path, fields @ ..] = args.as_slice() else {
        return Ok(ExitCode::from(2));
    };
    let data = fs::read(path)?;
    let mut out = io::stdout().lock();
    if command == "slices" {
        for slice in slices(&data)? {
            let prefix = data.get(slice.offset..).unwrap_or_default();
            writeln!(
                out,
                "cputype=0x{:08x} subtype=0x{:08x} off=0x{:x} size={} magic={}",
                slice.cpu,
                slice.subtype,
                slice.offset,
                slice.size,
                magic(&prefix[..prefix.len().min(4)])
            )?;
        }
        return Ok(ExitCode::SUCCESS);
    }
    let blob = library(&data)?;
    let base = u64::from_le_bytes(bytes(blob, 0x48)?);
    let size = u64::from_le_bytes(bytes(blob, 0x50)?);
    let functions = functions(blob)?;
    match (command.to_str(), fields) {
        (Some("list"), _) => {
            let major = u16::from_le_bytes(bytes(blob, 6)?);
            let minor = u16::from_le_bytes(bytes(blob, 8)?);
            writeln!(
                out,
                "# MTLB version {major}.{minor}, {} functions, bitcode {size} bytes",
                functions.len()
            )?;
            for function in functions {
                let [a, b, c, d] = function.version;
                writeln!(
                    out,
                    "{:<9} {:>8}  AIR {a}.{b} MSL {c}.{d}  {}",
                    function.label(),
                    function.size.unwrap_or(0),
                    function.name.unwrap_or("None")
                )?;
            }
        }
        (Some("extract"), [name, destination, ..]) => {
            let function = functions
                .iter()
                .find(|f| f.name.map(OsStr::new) == Some(name.as_os_str()));
            let Some(function) = function else {
                return Err(format!("function not found: {}", name.to_string_lossy()).into());
            };
            let code = function.bitcode(blob, base)?;
            fs::write(destination, code)?;
            writeln!(
                out,
                "wrote {} ({} bytes)",
                Path::new(destination).display(),
                code.len()
            )?;
        }
        (Some("extract-all"), [destination, ..]) => {
            let directory = Path::new(destination);
            fs::create_dir_all(directory)?;
            for function in &functions {
                let name = function.name.ok_or("missing function name")?;
                if name.contains('/') {
                    return Err("expected a function name without path separators".into());
                }
                let code = function.bitcode(blob, base)?;
                fs::write(directory.join(format!("{name}.bc")), code)?;
                fs::write(
                    directory.join(format!("{name}.type")),
                    format!("{}\n", function.label()),
                )?;
            }
            writeln!(
                out,
                "wrote {} functions to {}",
                functions.len(),
                directory.display()
            )?;
        }
        _ => return Ok(ExitCode::from(2)),
    }
    out.flush()?;
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
