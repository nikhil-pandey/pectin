//! Sparse APFS transfers and writes.json, from tools/prepare/{apfs,layout}.py.

const INVALID: &str = "Unexpected sparse APFS extent";
const INPUT: &str = "Invalid write plan input";
const SECTOR: u64 = 512;
const MIB: u64 = 1 << 20;

fn number(text: &str) -> Result<u64, &'static str> {
    text.parse().map_err(|_| INPUT)
}

// layout.py supplies each resolved path as one ASCII JSON string. Check that
// the token is self-contained before inserting it in a write record.
fn check_path(file: &str) -> Result<(), &'static str> {
    let path = file
        .strip_prefix("\"/")
        .and_then(|s| s.strip_suffix('"'))
        .ok_or(INPUT)?;
    let mut bytes = path.bytes();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' => match bytes.next() {
                Some(b'"' | b'\\' | b'b' | b'f' | b'n' | b'r' | b't') => {}
                Some(b'u') => {
                    for _ in 0..4 {
                        if !bytes.next().is_some_and(|b| b.is_ascii_hexdigit()) {
                            return Err(INPUT);
                        }
                    }
                }
                _ => return Err(INPUT),
            },
            b'"' => return Err(INPUT),
            b' '..=b'~' => {}
            _ => return Err(INPUT),
        }
    }
    Ok(())
}

struct Source<'a> {
    file: &'a str,
    size: u64,
}

impl<'a> Source<'a> {
    fn read(line: &'a str) -> Result<Self, &'static str> {
        let (size, file) = line.split_once(' ').ok_or(INPUT)?;
        check_path(file)?;
        Ok(Self {
            file,
            size: number(size)?,
        })
    }

    fn whole(&self, offset: u64) -> String {
        format!(
            r#"{{"file": {}, "offset": {offset}, "skip": 0, "length": {}}}"#,
            self.file, self.size
        )
    }
}

fn sparse(input: &str, entries: &mut Vec<String>) -> Result<(), &'static str> {
    let mut lines = input.lines();
    let (target, source) = lines.next().ok_or(INPUT)?.split_once(' ').ok_or(INPUT)?;
    let target = number(target)?;
    let source = Source::read(source)?;
    let mut append = |first: u64, end: u64| -> Result<(), &'static str> {
        let offset = target.checked_add(first).ok_or(INVALID)?;
        entries.push(format!(
            r#"{{"file": {}, "offset": {offset}, "skip": {first}, "length": {}, "sourceSize": {}}}"#,
            source.file,
            end - first,
            source.size
        ));
        Ok(())
    };

    let mut first = 0;
    let mut pos = 0;
    for line in lines {
        let (begin, end) = line.split_once(' ').ok_or(INPUT)?;
        let begin = number(begin)?;
        let end = number(end)?;
        if begin < pos
            || begin >= end
            || end > source.size
            || !begin.is_multiple_of(SECTOR)
            || !end.is_multiple_of(SECTOR)
            || (pos == 0 && begin != 0)
        {
            return Err(INVALID);
        }
        // Bridge short gaps, including exactly one MiB.
        if begin - pos > MIB {
            append(first, pos)?;
            first = begin;
        }
        pos = end;
    }
    if pos == 0 {
        return Err("Empty APFS image");
    }
    append(first, pos)
}

pub fn extents(input: &str) -> Result<String, &'static str> {
    let mut entries = Vec::new();
    sparse(input, &mut entries)?;
    Ok(format!("[{}]", entries.join(", ")))
}

pub fn writes(input: &str, boot_offset: u64, backup_offset: u64) -> Result<String, &'static str> {
    let (iboot, rest) = input.split_once("\n\n").ok_or(INPUT)?;
    let (system, files) = rest.split_once("\n\n").ok_or(INPUT)?;
    let mut entries = Vec::new();
    sparse(iboot, &mut entries)?;
    sparse(system, &mut entries)?;

    let mut files = files.lines();
    let mut next = || Source::read(files.next().ok_or(INPUT)?);
    let start = next()?;
    let boot = next()?;
    let end = next()?;
    if files.next().is_some() {
        return Err(INPUT);
    }
    entries.push(boot.whole(boot_offset));
    entries.push(end.whole(backup_offset));
    // Publish the primary GPT and clear the persistent store last.
    entries.push(start.whole(0));
    Ok(format!("[{}]", entries.join(", ")))
}
