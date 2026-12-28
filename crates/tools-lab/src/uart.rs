//! Receive-only Debug Probe capture on the controller.
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use crate::{
    Result, host,
    logs::{Journal, Kind},
};

// Raspberry Pi Debug Probe USB descriptors, shared by both controllers.
pub const PROBE_VENDOR: u16 = 0x2e8a;
pub const PROBE_PRODUCT: u16 = 0x000c;

pub struct Port {
    pub path: String,
    pub serial: Option<String>,
}

impl Port {
    fn select(path: Option<&str>) -> Result<Self> {
        let mut ports = host::probes()?;
        if let Some(path) = path {
            return ports
                .into_iter()
                .find(|port| port.path == path)
                .ok_or_else(|| {
                    format!("{path} is not a Debug Probe listed by pctl uart list").into()
                });
        }
        match ports.len() {
            0 => Err("no Raspberry Pi Debug Probe found".into()),
            1 => Ok(ports.pop().unwrap()),
            _ => Err("multiple Debug Probes found. Select one with pctl uart capture PORT".into()),
        }
    }

    pub fn reader(&self) -> Result<Option<String>> {
        self.check_reader(false)
    }

    fn check_reader(&self, exclude_self: bool) -> Result<Option<String>> {
        let mut check = Command::new(host::LSOF);
        if exclude_self {
            check.args(["-a", "-p", &format!("^{}", std::process::id())]);
        }
        check.args(["-nP", "-Fpc", &self.path]);
        // Both names consume the same stream. lsof may return 1 when just
        // one of the two names is busy, so inspect the PID records first.
        #[cfg(target_os = "macos")]
        if let Some(name) = self.path.strip_prefix("/dev/cu.") {
            check.arg(format!("/dev/tty.{name}"));
        }
        let output = check
            .output()
            .map_err(|err| format!("cannot run {}: {err}", host::LSOF))?;
        let fields = String::from_utf8_lossy(&output.stdout);
        if fields.starts_with('p') {
            let command = fields.lines().find_map(|field| field.strip_prefix('c'));
            return Ok(Some(
                command
                    .unwrap_or("another process")
                    .escape_default()
                    .to_string(),
            ));
        }
        if output.status.code() == Some(1) && output.stderr.is_empty() && output.stdout.is_empty() {
            return Ok(None);
        }
        Err(format!(
            "cannot verify whether {} is idle: {}",
            self.path,
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into())
    }

    fn open(&self) -> Result<File> {
        self.require_idle(false)?;
        let file =
            File::open(&self.path).map_err(|err| format!("cannot open {}: {err}", self.path))?;
        // Recheck after open, before configuring or consuming the stream.
        self.require_idle(true)?;
        Ok(file)
    }

    fn configure(&self, file: &File) -> Result<()> {
        let status = Command::new(host::STTY)
            .args([
                "raw", "115200", "cs8", "-parenb", "-cstopb", "-ixon", "-ixoff", "-crtscts",
                "-echo", "min", "0", "time", "1",
            ])
            .stdin(file.try_clone()?)
            .status()
            .map_err(|err| format!("cannot run {}: {err}", host::STTY))?;
        if !status.success() {
            return Err(format!("cannot configure {}: stty {status}", self.path).into());
        }
        Ok(())
    }

    fn unique_by_serial(serial: &str) -> Result<Option<Self>> {
        let mut same = host::probes()?
            .into_iter()
            .filter(|port| port.serial.as_deref() == Some(serial));
        match (same.next(), same.next()) {
            (Some(port), None) => Ok(Some(port)),
            _ => Ok(None),
        }
    }

    fn matches_serial(&self, serial: &str) -> Result<bool> {
        Ok(Self::unique_by_serial(serial)?.is_some_and(|port| port.path == self.path))
    }

    fn device_id(&self) -> io::Result<Option<(u64, u64)>> {
        match fs::metadata(&self.path) {
            Ok(node) => Ok(Some((node.dev(), node.ino()))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn open_serial(&self, serial: &str) -> Result<Option<File>> {
        let file = self.open()?;
        // The name may have been reused during discovery or either idle check.
        let node = file.metadata()?;
        if !self.matches_serial(serial)? || self.device_id()? != Some((node.dev(), node.ino())) {
            return Ok(None);
        }
        self.configure(&file)?;
        Ok(Some(file))
    }

    fn reconnect(serial: &str) -> Result<(Self, File)> {
        loop {
            thread::sleep(Duration::from_secs(1));
            let Some(port) = Self::unique_by_serial(serial)? else {
                continue;
            };
            let Some(device) = port.device_id()? else {
                continue;
            };
            match port.open_serial(serial) {
                Ok(Some(file)) => return Ok((port, file)),
                Ok(None) => continue,
                Err(error) => {
                    // A second unplug can interrupt either idle check, open or stty.
                    // Report the error only if the same probe still owns this node.
                    if port.device_id()? == Some(device) && port.matches_serial(serial)? {
                        return Err(error);
                    }
                }
            }
        }
    }

    fn require_idle(&self, exclude_self: bool) -> Result<()> {
        if let Some(reader) = self.check_reader(exclude_self)? {
            return Err(format!(
                "{} is busy ({reader}). UART stays with that reader",
                self.path
            )
            .into());
        }
        Ok(())
    }
}

pub fn ports() -> Result<Vec<Port>> {
    host::probes()
}

fn fresh_boot(line: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(line) else {
        return false;
    };
    let Some((time, _)) = text.trim_start().split_once(" RPi: BOOTSYS ") else {
        return false;
    };
    time.split_once('.').is_some_and(|(seconds, fraction)| {
        !seconds.is_empty()
            && !fraction.is_empty()
            && seconds
                .bytes()
                .chain(fraction.bytes())
                .all(|c| c.is_ascii_digit())
    })
}

fn receive(journal: &Journal, mut file: File, path: &str) -> io::Result<String> {
    let device = match file.metadata() {
        Ok(device) => device,
        Err(error) => return Ok(error.to_string()),
    };
    let mut buffer = [0; 4096];
    let mut line = Vec::new();
    let mut previous_empty = None;
    let reason = loop {
        let started = Instant::now();
        let count = match file.read(&mut buffer) {
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => break error.to_string(),
        };
        // stty VTIME returns an empty read after 100 ms of silence. Preserve a
        // prompt or truncated panic even if the Pi never sends another byte.
        if count == 0 {
            if !line.is_empty() {
                journal.uart(Kind::Partial, &line)?;
                line.clear();
            }
            if !fs::metadata(path)
                .is_ok_and(|node| node.dev() == device.dev() && node.ino() == device.ino())
            {
                break "device removed".to_owned();
            }
            // A hung-up tty can keep its device node. Two empty reads
            // in less than one VTIME interval indicate EOF.
            if let Some(previous) = previous_empty.replace(started)
                && previous.elapsed() < Duration::from_millis(100)
            {
                break "device hung up".to_owned();
            }
            continue;
        }
        previous_empty = None;
        for &byte in &buffer[..count] {
            line.push(byte);
            if byte == b'\n' {
                let kind = if fresh_boot(&line) {
                    Kind::Boot
                } else {
                    Kind::Line
                };
                journal.uart(kind, &line)?;
                line.clear();
            } else if line.len() == 16 * 1024 {
                journal.uart(Kind::Partial, &line)?;
                line.clear();
            }
        }
    };
    if !line.is_empty() {
        journal.uart(Kind::Partial, &line)?;
    }
    Ok(reason)
}

/// Exclusive ownership lasts until this recorder is dropped.
pub struct Recorder {
    journal: Journal,
    _claim: File,
}

pub enum Status<'a> {
    Opening(&'a str),
    Connected(&'a str),
    Disconnected { port: &'a str, reason: &'a str },
}

impl Recorder {
    pub fn claim(journal: Journal) -> io::Result<Option<Self>> {
        Ok(journal.claim_uart()?.map(|_claim| Self { journal, _claim }))
    }

    pub fn capture(self, path: Option<&str>, mut notify: impl FnMut(Status<'_>)) -> Result<()> {
        let port = Port::select(path)?;
        notify(Status::Opening(&port.path));
        let file = port.open()?;
        port.configure(&file)?;
        self.record(port, file, notify)
    }

    /// Require a unique match before opening and again before configuring the port.
    pub fn capture_serial(self, serial: &str, mut notify: impl FnMut(Status<'_>)) -> Result<()> {
        let port = Port::unique_by_serial(serial)?.ok_or_else(|| {
            format!(
                "expected one Debug Probe with serial {}. Check pctl uart list",
                serial.escape_default()
            )
        })?;
        notify(Status::Opening(&port.path));
        let file = port
            .open_serial(serial)?
            .ok_or("Debug Probe changed during capture setup. Check pctl uart list")?;
        self.record(port, file, notify)
    }

    fn record(
        self,
        mut port: Port,
        mut file: File,
        mut notify: impl FnMut(Status<'_>),
    ) -> Result<()> {
        loop {
            self.journal
                .status(&format!("UART connected on {}", port.path))?;
            notify(Status::Connected(&port.path));
            let reason = receive(&self.journal, file, &port.path)?;
            self.journal
                .status(&format!("UART disconnected from {} ({reason})", port.path))?;
            notify(Status::Disconnected {
                port: &port.path,
                reason: &reason,
            });
            let Some(serial) = &port.serial else {
                return Err("no USB serial number for automatic reconnect".into());
            };
            (port, file) = Port::reconnect(serial)?;
        }
    }
}
