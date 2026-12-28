//! One private, append-only stream for the controller's lab commands and UART reader.
use std::env;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, IsTerminal, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::{Result, host, uart};

pub const HELP: &str = "Usage: pctl logs [OPTIONS]

Show the last 100 events from all sources, oldest first. Times are in UTC.

  -f, --follow     Follow new events and capture a single idle Debug Probe
  --source NAME    Show only uart, pctl or mark
  --since AGE      Show all events within a window such as 30s, 5m, 2h or 1d
  -n COUNT         Limit the initial view to the last COUNT matching events
  --json           Print one JSON object per event

Examples
  pctl logs -f -n 0
  pctl logs --source uart --since 5m";

const ACTIVE: &str = "events.jsonl";
const PREVIOUS: &str = "events.1.jsonl";
const FILE_LIMIT: u64 = 8 * 1024 * 1024;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Clone)]
pub struct Journal(PathBuf);

impl Journal {
    pub fn open() -> Result<Self> {
        let dir = host::log_dir()?;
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

    pub fn claim_uart(&self) -> io::Result<Option<File>> {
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

    pub fn record(&self, source: &str, message: &str) -> io::Result<()> {
        self.append(source, "message", message.as_bytes())
    }

    pub fn append(&self, source: &str, kind: &str, bytes: &[u8]) -> io::Result<()> {
        let _lock = self.lock()?;
        let mut row = format!(
            r#"{{"time_ms":{},"source":"{source}","kind":"{kind}","#,
            now_ms()
        );
        let message = String::from_utf8_lossy(bytes);
        if matches!(message, std::borrow::Cow::Owned(_)) {
            // Keep malformed serial bytes recoverable alongside the readable text.
            row.push_str(r#""raw_hex":""#);
            for byte in bytes {
                write!(row, "{byte:02x}").unwrap();
            }
            row.push_str(r#"","#);
        }
        row.push_str(r#""message":""#);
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
        row.push_str("\"}\n");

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
    fn read(&self, cursor: &mut Cursor) -> io::Result<Vec<u8>> {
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
        Ok(rows)
    }
}

#[derive(Default)]
struct Cursor {
    inode: u64,
    offset: u64,
}

#[derive(Default)]
struct Options {
    follow: bool,
    json: bool,
    source: Option<String>,
    since: Option<u64>,
    count: Option<usize>,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self> {
        let mut options = Self::default();
        while let Some(arg) = args.next() {
            let mut value = || {
                args.next()
                    .and_then(|value| value.into_string().ok())
                    .ok_or(HELP)
            };
            match arg.to_str().ok_or(HELP)? {
                "-f" | "--follow" => options.follow = true,
                "--json" => options.json = true,
                "--source" => {
                    let source = value()?;
                    if !matches!(source.as_str(), "uart" | "pctl" | "mark") {
                        return Err("expected --source uart, pctl or mark".into());
                    }
                    options.source = Some(source);
                }
                "-n" => options.count = Some(value()?.parse().map_err(|_| "expected -n COUNT")?),
                "--since" => {
                    let mut age = value()?;
                    let unit = match age.pop() {
                        Some('s') => 1000,
                        Some('m') => 60_000,
                        Some('h') => 3_600_000,
                        Some('d') => 86_400_000,
                        _ => return Err("expected --since DURATION, e.g. 5m".into()),
                    };
                    let millis = age
                        .parse::<u64>()
                        .ok()
                        .and_then(|n| n.checked_mul(unit))
                        .ok_or("invalid --since duration")?;
                    options.since = Some(now_ms().saturating_sub(millis));
                }
                other => return Err(format!("unknown logs option {other:?}\n{HELP}").into()),
            }
        }
        if options.count.is_none() && options.since.is_none() {
            options.count = Some(100);
        }
        Ok(options)
    }

    fn show(&self, rows: &[u8], count: Option<usize>) -> io::Result<()> {
        let mut stdout = io::stdout().lock();
        let color = stdout.is_terminal()
            && env::var_os("NO_COLOR").is_none()
            && env::var("TERM").as_deref() != Ok("dumb");
        // An interrupted write can split a UTF-8 character. Decode one row
        // at a time so it cannot block the entire history or live capture.
        let matching = rows
            .split(|&byte| byte == b'\n')
            .filter_map(|row| Event::parse(std::str::from_utf8(row).ok()?))
            .filter(|event| {
                self.source
                    .as_deref()
                    .is_none_or(|name| name == event.source)
                    && self.since.is_none_or(|time| event.time_ms >= time)
            });
        let recent = matching
            .rev()
            .take(count.unwrap_or(usize::MAX))
            .collect::<Vec<_>>();
        for event in recent.into_iter().rev() {
            if self.json {
                writeln!(stdout, "{}", event.row)?;
            } else {
                let time = event.time_ms;
                let seconds = time / 1000;
                let hour = seconds / 3600 % 24;
                let minute = seconds / 60 % 60;
                let second = seconds % 60;
                let millis = time % 1000;
                if event.kind == "boot" {
                    writeln!(stdout, "────────── Pi boot ──────────")?;
                }
                write!(stdout, "{hour:02}:{minute:02}:{second:02}.{millis:03}Z ")?;
                if color {
                    let code = match event.source {
                        "mark" => 33,
                        "pctl" => 36,
                        _ => 2,
                    };
                    write!(stdout, "\x1b[{code}m[{}]\x1b[0m", event.source)?;
                } else {
                    write!(stdout, "[{}]", event.source)?;
                }
                writeln!(stdout, " {}", event.text())?;
            }
        }
        stdout.flush()
    }
}

// Read only the fixed JSONL schema written above. The last field is the sole
// arbitrary string. Control characters stay escaped when shown on a terminal.
struct Event<'a> {
    row: &'a str,
    time_ms: u64,
    source: &'a str,
    kind: &'a str,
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
            source,
            kind,
            message,
        })
    }

    fn text(&self) -> String {
        let mut text = String::with_capacity(self.message.len());
        let mut chars = self.message.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.as_str() {
                    "n" | r"r\n" if self.source == "uart" => break,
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

pub fn run(args: impl Iterator<Item = OsString>) -> Result<()> {
    let options = Options::parse(args)?;
    let journal = Journal::open()?;
    let mut cursor = Cursor::default();
    let history = journal.read(&mut cursor)?;
    options.show(&history, options.count)?;
    drop(history);
    if !options.follow {
        if cursor.offset == 0 && !options.json && io::stdout().is_terminal() {
            eprintln!("No events yet. Run pctl logs -f to follow a boot.");
        }
        return Ok(());
    }
    uart::start_if_idle(journal.clone())?;
    loop {
        thread::sleep(Duration::from_millis(100));
        let rows = journal.read(&mut cursor)?;
        if !rows.is_empty() {
            options.show(&rows, None)?;
        }
    }
}
