//! One private, append-only stream for the controller's lab commands and UART reader.
use std::fmt::Write as _;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{Result, Sample, inventory::Inventory};

const ACTIVE: &str = "events.jsonl";
const PREVIOUS: &str = "events.1.jsonl";
const FILE_LIMIT: u64 = 8 * 1024 * 1024;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Clone)]
pub struct Journal(PathBuf);

impl Journal {
    pub fn open() -> Result<Self> {
        let dir = Inventory::open()?.state_dir;
        DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        Ok(Self(dir))
    }

    fn file(&self, name: &str) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .mode(0o600)
            .open(self.0.join(name))
    }

    pub(crate) fn claim_uart(&self) -> io::Result<Option<File>> {
        let file = self.file("uart.lock")?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(fs::TryLockError::WouldBlock) => Ok(None),
            Err(fs::TryLockError::Error(error)) => Err(error),
        }
    }

    // Lock a stable file across rename, so commands can append during a capture.
    fn lock(&self) -> io::Result<File> {
        let lock = self.file("events.lock")?;
        lock.lock()?;
        Ok(lock)
    }

    pub fn mark(&self, message: &str) -> io::Result<u64> {
        let time = now_ms();
        let mut row = header(time, Source::Mark, Kind::Message);
        self.append(&mut row, message)?;
        Ok(time)
    }

    pub(crate) fn status(&self, message: &str) -> io::Result<()> {
        self.message(Source::Pctl, Kind::Message, message.as_bytes())
    }

    pub(crate) fn uart(&self, kind: Kind, bytes: &[u8]) -> io::Result<()> {
        self.message(Source::Uart, kind, bytes)
    }

    /// Return the recorded JSON line so a streaming client can forward it verbatim.
    pub fn sample(&self, sample: &Sample) -> io::Result<String> {
        let mut row = header(sample.time_ms, Source::Metrics, Kind::Sample);
        row.push_str(r#""metrics":"#);
        sample.write_json(&mut row);
        row.push(',');
        self.append(&mut row, &sample.summary())?;
        Ok(row)
    }

    fn message(&self, source: Source, kind: Kind, bytes: &[u8]) -> io::Result<()> {
        let mut row = header(now_ms(), source, kind);
        let message = String::from_utf8_lossy(bytes);
        if matches!(message, std::borrow::Cow::Owned(_)) {
            // Keep malformed serial bytes recoverable alongside the readable text.
            row.push_str(r#""raw_hex":""#);
            for byte in bytes {
                write!(row, "{byte:02x}").unwrap();
            }
            row.push_str(r#"","#);
        }
        self.append(&mut row, &message)
    }

    fn append(&self, row: &mut String, message: &str) -> io::Result<()> {
        row.push_str(r#""message":"#);
        quote(row, message);
        row.push_str("}\n");
        let _lock = self.lock()?;
        let size = row.len() as u64;
        if size > FILE_LIMIT {
            return Err(io::Error::other("event exceeds the log size limit"));
        }
        let mut file = self.file(ACTIVE)?;
        let len = file.metadata()?.len();
        // A previous writer may have stopped mid-record. Keep those bytes
        // separate so the next event remains readable, even after a short write.
        let mut last = [0];
        if len > 0 {
            file.read_exact_at(&mut last, len - 1)?;
        }
        let interrupted = len > 0 && last[0] != b'\n';
        if len + size + u64::from(interrupted) > FILE_LIMIT {
            fs::rename(self.0.join(ACTIVE), self.0.join(PREVIOUS))?;
            file = self.file(ACTIVE)?;
        } else if interrupted {
            file.write_all(b"\n")?;
        }
        file.write_all(row.as_bytes())
    }

    // Read through the end of the old file if rotation happened between polls.
    // Drop the lock before printing anything to a potentially slow consumer.
    pub fn read(&self, cursor: &mut Cursor) -> io::Result<Batch> {
        let _lock = self.lock()?;
        let mut file = self.file(ACTIVE)?;
        let inode = file.metadata()?.ino();
        let mut rows = Vec::new();
        if cursor.inode != inode {
            let previous = self.0.join(PREVIOUS);
            if previous.try_exists()? {
                let mut old = File::open(previous)?;
                if old.metadata()?.ino() == cursor.inode {
                    old.seek(SeekFrom::Start(cursor.offset))?;
                }
                old.read_to_end(&mut rows)?;
                rows.push(b'\n');
            }
            cursor.inode = inode;
            cursor.offset = 0;
        }
        file.seek(SeekFrom::Start(cursor.offset))?;
        cursor.offset += file.read_to_end(&mut rows)? as u64;
        Ok(Batch(rows))
    }
}

/// Controller-wide observations. A probe may have moved since the recording.
/// Keep the last lease per interface and never cross a recorded boot boundary.
pub fn recovery_addresses() -> Result<Vec<(std::net::Ipv4Addr, &'static str)>> {
    let dir = Inventory::open()?.state_dir;
    if !dir.join(ACTIVE).try_exists()? {
        return Ok(Vec::new());
    }
    let batch = Journal::open()?.read(&mut Cursor::default())?;
    let mut leases = Vec::new();
    for event in batch
        .events()
        .rev()
        .filter(|event| event.source == Source::Uart)
    {
        let line = event.text();
        if event.kind == Kind::Boot || line.contains("Darwin Kernel Version") {
            break;
        }
        let Some(rest) = line.trim().strip_prefix("Pectin recovery address ") else {
            continue;
        };
        let mut fields = rest.split_whitespace();
        let Some(address) = fields
            .next()
            .and_then(|ip| ip.parse::<std::net::Ipv4Addr>().ok())
        else {
            continue;
        };
        let interface = match fields.next() {
            Some("(eth0)") => "Ethernet",
            Some("(wlan0)") => "Wi-Fi",
            None => "UART",
            _ => continue,
        };
        if !leases.iter().any(|(_, previous)| *previous == interface) {
            leases.push((address, interface));
        }
    }
    Ok(leases)
}

#[derive(Default)]
pub struct Cursor {
    inode: u64,
    offset: u64,
}

fn header(time_ms: u64, source: Source, kind: Kind) -> String {
    format!(
        r#"{{"time_ms":{time_ms},"source":"{}","kind":"{}","#,
        source.as_str(),
        kind.as_str()
    )
}

pub(crate) fn quote(row: &mut String, message: &str) {
    row.push('"');
    for ch in message.chars() {
        match ch {
            '"' => row.push_str(r#"\""#),
            '\\' => row.push_str(r"\\"),
            '\n' => row.push_str(r"\n"),
            '\r' => row.push_str(r"\r"),
            '\t' => row.push_str(r"\t"),
            ch if ch.is_control() => write!(row, "\\u{:04x}", ch as u32).unwrap(),
            ch => row.push(ch),
        }
    }
    row.push('"');
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Uart,
    Pctl,
    Mark,
    Metrics,
}

impl Source {
    pub fn parse(value: &str) -> Option<Self> {
        [Self::Uart, Self::Pctl, Self::Mark, Self::Metrics]
            .into_iter()
            .find(|source| source.as_str() == value)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Uart => "uart",
            Self::Pctl => "pctl",
            Self::Mark => "mark",
            Self::Metrics => "metrics",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Message,
    Boot,
    Line,
    Partial,
    Sample,
}

impl Kind {
    fn parse(value: &str) -> Option<Self> {
        [
            Self::Message,
            Self::Boot,
            Self::Line,
            Self::Partial,
            Self::Sample,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == value)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::Boot => "boot",
            Self::Line => "line",
            Self::Partial => "partial",
            Self::Sample => "sample",
        }
    }
}

pub struct Batch(Vec<u8>);

impl Batch {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn events(&self) -> impl DoubleEndedIterator<Item = Event<'_>> {
        // An interrupted write can split a UTF-8 character. Decode one row
        // at a time so it cannot block the entire history or live capture.
        self.0
            .split(|&byte| byte == b'\n')
            .filter_map(|row| Event::parse(std::str::from_utf8(row).ok()?))
    }
}

// Read the fixed JSONL envelope. The last field is always the escaped message.
pub struct Event<'a> {
    row: &'a str,
    pub time_ms: u64,
    pub source: Source,
    pub kind: Kind,
    message: &'a str,
}

impl<'a> Event<'a> {
    fn parse(row: &'a str) -> Option<Self> {
        let (time, rest) = row
            .strip_prefix(r#"{"time_ms":"#)?
            .split_once(r#","source":""#)?;
        let (source, rest) = rest.split_once(r#"","kind":""#)?;
        let (kind, rest) = rest.split_once(r#"","#)?;
        let (_, message) = rest.split_once(r#""message":""#)?;
        let message = message.strip_suffix(r#""}"#)?;
        // An interrupted message can end in \"}. Only an even run of
        // backslashes leaves the apparent closing quote unescaped.
        let backslashes = message.bytes().rev().take_while(|&b| b == b'\\').count();
        if !backslashes.is_multiple_of(2) {
            return None;
        }
        Some(Self {
            row,
            time_ms: time.parse().ok()?,
            source: Source::parse(source)?,
            kind: Kind::parse(kind)?,
            message,
        })
    }

    pub fn json(&self) -> &'a str {
        self.row
    }

    /// Keep control characters escaped when showing messages on a terminal.
    pub fn text(&self) -> String {
        let mut text = String::with_capacity(self.message.len());
        let mut chars = self.message.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.as_str() {
                    "n" | r"r\n" if self.source == Source::Uart => break,
                    rest if rest.starts_with(['"', '\\']) => {
                        text.push(chars.next().unwrap());
                        continue;
                    }
                    _ => {}
                }
            }
            text.push(ch);
        }
        text
    }
}
