//! Serialize AIR stitching metadata for Metal's MTLStitchingReflectionDeserializer.
//! See graphics/compiler/air_stitch.h and tests/graphics/test_air_stitch.c.

pub(crate) mod constants;
mod ffi;
mod types;

use crate::llvm::{MAX_OPS, Module, Value};
use crate::metadata::VOID;
use crate::storage::{OutOfMemory, Storage};
use constants::Declaration;
use core::ffi::c_int;
use core::fmt::{self, Write};
use core::mem::MaybeUninit;
use ffi::Blob;

enum Error<'m> {
    Memory,
    Stitch(&'static [u8]),
    Detail(&'static [u8], &'m [u8], &'static [u8]),
    Ambiguous(usize),
    Vector(&'m [u8], i64),
    Matrix(&'m [u8], i64, i64),
    Constants(&'static [u8]),
    Unsupported(&'m [u8], &'m [u8]),
    LongName(&'m [u8]),
    Limit(usize),
    Mismatch(Declaration<'m>, u32, u32),
    Required(&'m [u8]),
}

impl From<OutOfMemory> for Error<'_> {
    fn from(_: OutOfMemory) -> Self {
        Self::Memory
    }
}

type Result<'m, T> = core::result::Result<T, Error<'m>>;

// Match snprintf's byte truncation, including non-UTF-8 AIR names. The caller
// can supply an uninitialized buffer and only the message and NUL are written.
struct Diagnostic<'a>(&'a mut [MaybeUninit<u8>]);

impl Diagnostic<'_> {
    fn push(&mut self, bytes: &[u8]) {
        if !self.0.is_empty() {
            let count = bytes.len().min(self.0.len() - 1);
            let (prefix, rest) = core::mem::take(&mut self.0).split_at_mut(count);
            prefix.write_copy_of_slice(&bytes[..count]);
            rest[0].write(0);
            self.0 = rest;
        }
    }

    fn report(&mut self, error: Error<'_>) -> c_int {
        match error {
            Error::Memory => self.push(b"out of memory"),
            Error::Stitch(message) => {
                self.push(b"stitching reflection: ");
                self.push(message);
            }
            Error::Detail(prefix, name, suffix) => {
                self.push(b"stitching reflection: ");
                self.push(prefix);
                self.push(name);
                self.push(suffix);
            }
            Error::Ambiguous(n) => {
                let _ = write!(
                    self,
                    "stitching reflection: {n} stitchable functions, none named"
                );
            }
            Error::Vector(element, n) => {
                self.push(b"stitching reflection: unsupported vector type (");
                self.push(element);
                let _ = write!(self, " x {n})");
            }
            Error::Matrix(element, cols, rows) => {
                self.push(b"stitching reflection: unsupported matrix type (");
                self.push(element);
                let _ = write!(self, " {cols}x{rows})");
            }
            Error::Constants(message) => {
                self.push(b"function constants: ");
                self.push(message);
            }
            Error::Unsupported(name, ty) => {
                self.push(b"function constants: ");
                self.push(name);
                self.push(b" has unsupported type ");
                self.push(ty);
            }
            Error::LongName(name) => {
                self.push(b"function constants: name ");
                self.push(&name[..40]);
                self.push(b"... too long");
            }
            Error::Limit(n) => {
                let _ = write!(self, "function constants: {n} declared (128 handled)");
            }
            Error::Mismatch(key, dt, size) => {
                self.push(b"function constant ");
                self.push(key.name);
                let _ = write!(
                    self,
                    " is MTLDataType {} ({} bytes), given {dt} ({size} bytes)",
                    key.data_type, key.size
                );
            }
            Error::Required(name) => {
                self.push(b"required function constant ");
                self.push(name);
                self.push(b" has no value");
            }
        }
        -1
    }
}

impl Write for Diagnostic<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.push(text.as_bytes());
        Ok(())
    }
}

fn stitching_info<'m>(module: &'m Module, function: Option<&'m [u8]>) -> Result<'m, Value<'m>> {
    let scratch = Storage::default();
    let visible = module.named(c"air.visible", &scratch)?;
    if visible.is_empty() {
        return Err(Error::Stitch(
            b"no !air.visible metadata (not a stitchable function)",
        ));
    }
    let mut found = None;
    let mut matches = 0;
    for entry in visible {
        let mut record = [Value::default(); MAX_OPS];
        let [value, metadata @ ..] = entry.record(&mut record) else {
            continue;
        };
        if function.is_some() && value.function_name() != function {
            continue;
        }
        for &node in metadata {
            let mut info = [Value::default(); MAX_OPS];
            if matches!(node.record(&mut info), [tag, ..] if tag.string() == Some(b"air.stitching_info"))
            {
                found = Some(node);
                matches += 1;
                break;
            }
        }
    }
    if function.is_none() && matches > 1 {
        return Err(Error::Ambiguous(matches));
    }
    found.ok_or(Error::Detail(
        b"no air.stitching_info for ",
        function.unwrap_or(b"the module"),
        b"",
    ))
}

impl Blob {
    fn word(&mut self, value: u32) -> core::result::Result<(), OutOfMemory> {
        self.append(&value.to_le_bytes())
    }

    fn string(&mut self, name: &[u8]) -> core::result::Result<(), OutOfMemory> {
        self.append(name)?;
        self.append(&[0])
    }

    fn entry<'m>(&mut self, name: &[u8], node: Value<'m>) -> Result<'m, ()> {
        self.string(name)?;
        self.word(0x14)?;
        self.word(0)?;
        self.word(0)?;
        if !node.present() {
            // A null result type denotes void.
            self.word(VOID)?;
            self.append(&[0; 28])?;
            return Ok(());
        }
        let mut record = [Value::default(); MAX_OPS];
        match node.record(&mut record) {
            [tag, ty, ..] if tag.string() == Some(b"air.stitching_type") => self.write_type(*ty, 0),
            _ => Err(Error::Stitch(b"malformed air.stitching_type")),
        }
    }
}

fn reflection<'m>(module: &'m Module, function: Option<&'m [u8]>) -> Result<'m, Blob> {
    let info = stitching_info(module, function)?;
    if info.count() > MAX_OPS {
        return Err(Error::Stitch(b"too many arguments"));
    }
    let mut record = [Value::default(); MAX_OPS];
    let (result, arguments) = match info.record(&mut record) {
        [_, result, arguments @ ..] => (*result, arguments),
        _ => (Value::default(), &[][..]),
    };

    // Compiler reply header. Of the four (offset, length) pairs only
    // the first has data. Empty sections start after the final padding.
    const HEADER: usize = 0x50;
    let mut blob = Blob::default();
    blob.append(&0x8ef13c710u64.to_le_bytes())?;
    blob.append(&0x134b112u64.to_le_bytes())?;
    blob.append(&(HEADER as u64).to_le_bytes())?;
    blob.append(&[0; HEADER - 0x18])?;
    blob.append(b"MTLPSBIN")?;
    blob.word(0x20001)?;
    blob.string(b"")?;
    blob.word(0)?;
    let arguments_end = blob.len();
    blob.word(0)?;
    blob.word((arguments.len() + 1) as u32)?;
    for argument in arguments {
        let mut fields = [Value::default(); MAX_OPS];
        match argument.record(&mut fields) {
            [tag, ty, name, ..] if tag.string() == Some(b"air.stitching_argument") => {
                blob.entry(name.string().unwrap_or_default(), *ty)?;
            }
            _ => return Err(Error::Stitch(b"malformed air.stitching_argument")),
        }
    }
    blob.entry(b"", result)?;
    for _ in 0..=arguments.len() {
        blob.word(0)?;
    }
    blob.patch(arguments_end, &((blob.len() - HEADER) as u32).to_le_bytes());
    blob.word(u32::MAX)?;
    blob.append(&[0; 24])?; // No extra data.
    let bindings_end = blob.len();
    blob.word(0)?;
    blob.word(0)?; // No global bindings.
    let section_length = blob.len() - HEADER;
    blob.patch(bindings_end, &(section_length as u32).to_le_bytes());
    blob.patch(0x18, &(section_length as u64).to_le_bytes());
    blob.append(&[0; 8][..blob.len().next_multiple_of(8) - blob.len()])?;
    for offset in [0x20, 0x30, 0x40] {
        blob.patch(offset, &(blob.len() as u64).to_le_bytes());
    }
    Ok(blob)
}
