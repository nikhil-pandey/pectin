//! Ordered image payloads and Stage 1 transfers from kernel/image.py.

use std::io::{self, Read, Write};

pub fn align64(length: u64) -> Result<u64, &'static str> {
    length
        .checked_next_multiple_of(64)
        .ok_or("Image length overflow")
}

pub struct Payload {
    offset: u64,
    pub length: u64,
    aligned: u64,
}

impl Payload {
    /// Stage 1's copy64 advances x1 to the end of the aligned destination.
    pub fn transfer(
        &self,
        name: &str,
        start: u64,
        limit: u64,
        clean: bool,
    ) -> Result<String, String> {
        let size = self.aligned;
        if !start.is_multiple_of(64) || start.checked_add(size).is_none_or(|end| end > limit) {
            return Err(format!(
                "{name} cannot fit its aligned transfer in [{start:#x}, {limit:#x})"
            ));
        }
        if size == 0 {
            return Ok(String::new());
        }
        let offset = self.offset;
        let mut code = format!(
            "
    adr     x10, _start
    ldr     x11, ={offset:#x}
    add     x0, x10, x11
    ldr     x1, ={start:#x}
    ldr     x2, ={size:#x}
    bl      copy64
"
        );
        if clean {
            code.push_str(&format!(
                "
    ldr     x0, ={start:#x}
1:  dc      cvac, x0
    add     x0, x0, #64
    cmp     x0, x1
    b.lo    1b
"
            ));
        }
        Ok(code)
    }
}

pub struct ImageLayout {
    reserved: u64,
    pub size: u64,
    pub payloads: Vec<Payload>,
}

impl ImageLayout {
    pub fn new(reserved: u64, limit: u64, lengths: &[u64]) -> Result<Self, &'static str> {
        if reserved == 0 || !reserved.is_multiple_of(64) {
            return Err("Invalid image prefix reservation");
        }
        let mut size = reserved;
        let mut payloads = Vec::with_capacity(lengths.len());
        for &length in lengths {
            let aligned = align64(length)?;
            payloads.push(Payload {
                offset: size,
                length,
                aligned,
            });
            size = size.checked_add(aligned).ok_or("Image length overflow")?;
        }
        if size >= limit {
            return Err("Runtime image reaches the mailbox reservation");
        }
        Ok(Self {
            reserved,
            size,
            payloads,
        })
    }

    /// The input contains the assembled prefix and each original payload without padding.
    pub fn write(
        &self,
        prefix: u64,
        mut input: impl Read,
        mut output: impl Write,
    ) -> io::Result<()> {
        if prefix == 0 || prefix > self.reserved {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Image prefix does not fit its reservation",
            ));
        }
        let mut write_padded = |length, extent| -> io::Result<()> {
            if io::copy(&mut input.by_ref().take(length), &mut output)? != length {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Truncated image input",
                ));
            }
            io::copy(&mut io::repeat(0).take(extent - length), &mut output)?;
            Ok(())
        };
        write_padded(prefix, self.reserved)?;
        for payload in &self.payloads {
            write_padded(payload.length, payload.aligned)?;
        }
        if input.read(&mut [0])? != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Image grew after layout",
            ));
        }
        output.flush()
    }
}
