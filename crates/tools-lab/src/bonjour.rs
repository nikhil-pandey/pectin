//! Untrusted SSH suggestions from local DNS-SD advertisements.
//! Output formats follow [dns-sd](https://github.com/apple-oss-distributions/mDNSResponder/blob/main/Clients/dns-sd.c)
//! and [avahi-browse](https://github.com/avahi/avahi/blob/master/avahi-utils/avahi-browse.c).
use std::collections::BTreeSet;
use std::io::{self, ErrorKind, Read};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::Result;

/// Browse for SSH services without connecting to them or inferring a device identity.
pub fn ssh_hosts() -> Result<Vec<String>> {
    #[cfg(target_os = "macos")]
    let (program, args) = ("/usr/bin/dns-sd", ["-t", "2", "-Z", "_ssh._tcp", "local."]);
    #[cfg(target_os = "linux")]
    let (program, args) = ("avahi-browse", ["-rtpk", "-d", "local", "_ssh._tcp"]);

    // A socket lets us bound reads even if the browser or its daemon stalls.
    let (reader, writer) = UnixStream::pair()?;
    reader.set_read_timeout(Some(Duration::from_millis(50)))?;
    let mut child = Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(OwnedFd::from(writer))
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("cannot start {program} for Bonjour discovery ({error})"))?;
    let mut records = Vec::new();
    let finished = collect(&mut child, reader, &mut records);
    if !matches!(finished, Ok(true)) {
        let _ = child.kill();
    }
    let status = child.wait()?;
    if finished? && !status.success() {
        #[cfg(target_os = "linux")]
        return Err(format!("Bonjour unavailable. Check that Avahi is running ({status})").into());
        #[cfg(target_os = "macos")]
        return Err(format!("{program} failed with {status}").into());
    }

    // Ignore an incomplete final record when the browse limit was reached.
    let text = String::from_utf8_lossy(&records);
    let complete = text.rsplit_once('\n').map_or("", |(lines, _)| lines);
    let hosts: BTreeSet<_> = ssh_targets(complete).filter_map(local_hostname).collect();
    Ok(hosts.into_iter().collect())
}

fn collect(child: &mut Child, mut reader: UnixStream, records: &mut Vec<u8>) -> io::Result<bool> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut buffer = [0; 4096];
    while records.len() < 256 * 1024 && Instant::now() < deadline {
        match reader.read(&mut buffer) {
            Ok(0) => {
                if child.try_wait()?.is_some() {
                    return Ok(true);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(count) => records.extend_from_slice(&buffer[..count]),
            Err(error) => match error.kind() {
                ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut => continue,
                _ => return Err(error),
            },
        }
    }
    Ok(false)
}

#[cfg(target_os = "macos")]
fn ssh_targets(records: &str) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    records.lines().filter_map(move |line| {
        // dns-sd -Z escapes quotes and backslashes in TXT values but prints
        // embedded newlines literally. Ignore the entire quoted value.
        let txt = if quoted {
            line
        } else {
            let (owner, data) = line.split_once(' ')?;
            if !owner.ends_with("._ssh._tcp") {
                return None;
            }
            let data = data.trim_start();
            if let Some(srv) = data.strip_prefix("SRV ") {
                let mut fields = srv.split_ascii_whitespace();
                if fields.nth(2)? != "22" {
                    return None;
                }
                return fields.next();
            }
            data.strip_prefix("TXT ")?
        };
        let mut bytes = txt.bytes();
        while let Some(byte) = bytes.next() {
            match byte {
                b'\\' => {
                    bytes.next();
                }
                b'"' => quoted = !quoted,
                _ => {}
            }
        }
        None
    })
}

#[cfg(target_os = "linux")]
fn ssh_targets(records: &str) -> impl Iterator<Item = &str> {
    // Only '=' lines have resolved targets. -k retains the literal service type.
    records.lines().filter_map(|line| {
        let mut fields = line.strip_prefix("=;")?.split(';');
        if fields.nth(3)? != "_ssh._tcp" || fields.next()? != "local" {
            return None;
        }
        let host = fields.next()?;
        (fields.nth(1)? == "22").then_some(host)
    })
}

fn local_hostname(target: &str) -> Option<String> {
    let host = target
        .strip_suffix('.')
        .unwrap_or(target)
        .to_ascii_lowercase();
    if host.len() > 253 || !host.ends_with(".local") {
        return None;
    }
    for label in host.split('.') {
        if !(1..=63).contains(&label.len())
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return None;
        }
    }
    Some(host)
}
