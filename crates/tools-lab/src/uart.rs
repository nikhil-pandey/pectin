//! Receive-only Debug Probe capture on the controller.
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

use crate::{Result, host, logs::Journal};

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

    fn reader(&self, exclude_self: bool) -> Result<Option<String>> {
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

    fn connect(&self) -> Result<File> {
        self.require_idle(false)?;
        let file =
            File::open(&self.path).map_err(|err| format!("cannot open {}: {err}", self.path))?;
        // Recheck after open, before configuring or consuming the stream.
        self.require_idle(true)?;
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
        Ok(file)
    }

    fn require_idle(&self, exclude_self: bool) -> Result<()> {
        if let Some(reader) = self.reader(exclude_self)? {
            return Err(format!(
                "{} is busy ({reader}). UART stays with that reader",
                self.path
            )
            .into());
        }
        Ok(())
    }
}

pub fn list() -> Result<()> {
    let ports = host::probes()?;
    if ports.is_empty() {
        eprintln!("pctl: no Raspberry Pi Debug Probe found");
    }
    for port in ports {
        let state = match port.reader(false)? {
            Some(reader) => format!("busy ({reader})"),
            None => "idle".to_owned(),
        };
        println!("{}  Raspberry Pi Debug Probe  {state}", port.path);
    }
    Ok(())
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
    let mut buffer = [0; 4096];
    let mut line = Vec::new();
    let reason = loop {
        let count = match file.read(&mut buffer) {
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => break error.to_string(),
        };
        // stty VTIME returns an empty read after 100 ms of silence. Preserve a
        // prompt or truncated panic even if the Pi never sends another byte.
        if count == 0 {
            if !line.is_empty() {
                journal.append("uart", "partial", &line)?;
                line.clear();
            }
            if !Path::new(path).exists() {
                break "device removed".to_owned();
            }
            continue;
        }
        for &byte in &buffer[..count] {
            line.push(byte);
            if byte == b'\n' {
                let kind = if fresh_boot(&line) { "boot" } else { "line" };
                journal.append("uart", kind, &line)?;
                line.clear();
            } else if line.len() == 16 * 1024 {
                journal.append("uart", "partial", &line)?;
                line.clear();
            }
        }
    };
    if !line.is_empty() {
        journal.append("uart", "partial", &line)?;
    }
    Ok(reason)
}

fn capture(journal: Journal, path: Option<&str>) -> Result<()> {
    let mut port = Port::select(path)?;
    loop {
        let file = port.connect()?;
        journal.record("pctl", &format!("UART connected on {}", port.path))?;
        eprintln!("pctl: recording live UART on {}", port.path);
        let reason = receive(&journal, file, &port.path)?;
        let message = format!("UART disconnected from {} ({reason})", port.path);
        journal.record("pctl", &message)?;
        eprintln!("pctl: {message}");
        let Some(serial) = &port.serial else {
            return Err("no USB serial number for automatic reconnect".into());
        };
        // Serial device names can be reused. Never follow a different probe.
        loop {
            thread::sleep(Duration::from_secs(1));
            let mut same = host::probes()?
                .into_iter()
                .filter(|p| p.serial.as_ref() == Some(serial));
            if let Some(found) = same.next()
                && same.next().is_none()
            {
                port = found;
                break;
            }
        }
    }
}

pub fn run(path: Option<&str>) -> Result<()> {
    let journal = Journal::open()?;
    let _claim = journal
        .claim_uart()?
        .ok_or("pctl is already capturing UART")?;
    capture(journal, path)
}

pub fn start_if_idle(journal: Journal) -> io::Result<()> {
    let Some(claim) = journal.claim_uart()? else {
        eprintln!(
            "pctl: following another pctl recorder. Check pctl uart list for the current reader."
        );
        return Ok(());
    };
    thread::spawn(move || {
        let _claim = claim;
        if let Err(error) = capture(journal, None) {
            eprintln!("pctl: {error}. Following the existing log.");
        }
    });
    Ok(())
}
