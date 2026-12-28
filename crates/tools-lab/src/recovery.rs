//! Trial boot commands for the pinned Linux recovery environment.
use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Seek, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;

use crate::{Result, SshFailure, host, inspect, inventory::Device, logs::Journal, ssh};

#[derive(Clone, Copy)]
pub enum Action<'a> {
    Status,
    Deploy(&'a Path),
    Boot,
    Rollback,
}

impl Action<'_> {
    fn connect_seconds(self) -> u32 {
        match self {
            Self::Status => inspect::CONNECT_SECONDS,
            _ => crate::SSH_CONNECT_SECONDS,
        }
    }
}

pub struct Report {
    pub status: ExitStatus,
    pub outcome: Outcome,
}

pub enum Outcome {
    Status {
        image: &'static str,
        available: String,
    },
    Deployed(&'static str),
    RolledBack,
    BootRequested(&'static str),
    Unrecognized,
    Failed(Failure),
}

pub enum Failure {
    Ssh(SshFailure),
    Protocol,
    Busy,
    BootFiles,
    Selection,
    TooLarge,
    Header,
    Checksum,
    Other,
}

/// Always forward stdout to scripts. Interactive clients can replace a small,
/// recognized success response with a report and still receive all other bytes.
pub enum Output<'a> {
    Stream(&'a mut dyn Write),
    Unrecognized(&'a mut dyn Write),
}

// Only recognize complete responses from recovery/pctl-recovery. A successful
// SSH exit by itself doesn't identify the image selected for the next trial.
fn confirmation(action: Action<'_>, bytes: &[u8]) -> Option<Outcome> {
    let lines: Vec<_> = std::str::from_utf8(bytes).ok()?.lines().collect();
    match (action, lines.as_slice()) {
        (Action::Status, ["Pectin recovery on pctl-recovery", check, header, row]) => {
            if !header
                .split_ascii_whitespace()
                .eq("Filesystem Size Used Available Use% Mounted on".split(' '))
            {
                return None;
            }
            let fields: Vec<_> = row.split_ascii_whitespace().collect();
            let ["/dev/mmcblk0p2", _, _, available, _, "/boot"] = fields.as_slice() else {
                return None;
            };
            let number = available
                .strip_suffix(['K', 'M', 'G', 'T'])
                .unwrap_or(available);
            if !number.parse::<f64>().ok()?.is_finite() {
                return None;
            }
            Some(Outcome::Status {
                image: verified_image(check)?,
                available: available.to_string(),
            })
        }
        (Action::Deploy(_), [check, selection]) => {
            let image = verified_image(check)?;
            (image != "kernel_2712.img"
                && *selection == format!("Selected {image} for the next pctl boot"))
            .then_some(Outcome::Deployed(image))
        }
        (Action::Rollback, ["Selected kernel_2712.img for the next pctl boot"]) => {
            Some(Outcome::RolledBack)
        }
        (Action::Boot, [check, "Requesting one Pectin boot"]) => {
            Some(Outcome::BootRequested(verified_image(check)?))
        }
        _ => None,
    }
}

// The original is covered by /etc/boot.sha256. The handler prints its
// digest, whereas each deployed image has its own sha256sum -c result.
fn verified_image(line: &str) -> Option<&'static str> {
    match line {
        "pctl-a.img: OK" => Some("pctl-a.img"),
        "pctl-b.img: OK" => Some("pctl-b.img"),
        _ => {
            let digest = line.strip_suffix("  kernel_2712.img")?;
            (digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
                .then_some("kernel_2712.img")
        }
    }
}

fn deployment(path: &Path) -> Result<(File, String)> {
    let mut image = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let metadata = image.metadata()?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err("KERNEL must be a nonempty regular file".into());
    }

    let output = host::sha256()
        .stdin(image.try_clone()?)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| format!("cannot run SHA-256 utility: {error}"))?;
    if !output.status.success() {
        return Err(format!("SHA-256 utility failed with {}", output.status).into());
    }
    let hash = std::str::from_utf8(&output.stdout)?
        .split_ascii_whitespace()
        .next()
        .ok_or("missing SHA-256 digest")?;
    if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("invalid SHA-256 digest".into());
    }
    // The descriptor passed to the hash utility shares the file offset with image.
    image.rewind()?;
    Ok((image, hash.to_owned()))
}

/// A recovery archive has one host key, recorded by prepare.py alongside the output.
pub fn validate_pin(path: &Path) -> Result<String> {
    if !path.is_file() || path.metadata()?.len() > 4096 {
        return Err(format!(
            "expected the known_hosts file from card preparation at {}",
            path.display()
        )
        .into());
    }
    let text = fs::read_to_string(path)?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let mut fields = lines.next().unwrap_or_default().split_whitespace();
    if fields.next() != Some("pctl-recovery")
        || fields.next() != Some("ssh-ed25519")
        || fields.next().is_none()
        || lines.next().is_some()
    {
        return Err(
            "use the single pctl-recovery host key from this card's preparation output".into(),
        );
    }
    let result = Command::new(if cfg!(target_os = "macos") {
        "/usr/bin/ssh-keygen"
    } else {
        "ssh-keygen"
    })
    .args(["-l", "-E", "sha256", "-f"])
    .arg(path)
    .output()?;
    if !result.status.success() {
        return Err("ssh-keygen could not read the recovery host key".into());
    }
    let fingerprint = std::str::from_utf8(&result.stdout)?
        .split_ascii_whitespace()
        .nth(1)
        .ok_or("missing recovery key fingerprint")?;
    Ok(fingerprint.to_owned())
}

fn pin(command: &mut Command, path: &Path) -> Result<()> {
    let path = path.to_str().ok_or("invalid recovery host key path")?;
    if path.is_empty() || path.contains(['"', '\\', '\n', '\r', '%', '$']) {
        return Err("invalid recovery host key path".into());
    }
    command
        .arg("-oHostKeyAlias=pctl-recovery")
        .arg(format!("-oUserKnownHostsFile=\"{path}\""));
    Ok(())
}

pub fn run(
    host: &str,
    action: Action<'_>,
    stdout: Output<'_>,
    stderr: impl Write + Send,
    warn: impl Fn(String) + Sync,
) -> Result<Report> {
    let mut command = ssh(host, action.connect_seconds())?;
    if let Some(path) = env::var_os("PCTL_KNOWN_HOSTS") {
        pin(&mut command, Path::new(&path))?;
    }
    execute(command, host, action, stdout, stderr, warn)
}

/// SSH opens known_hosts after the deployment image has been hashed. Keep one
/// verified copy throughout the operation even if the card files are restaged.
struct CardPin(PathBuf);

impl Drop for CardPin {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

impl CardPin {
    fn snapshot(device: &Device) -> Result<Self> {
        let path = device
            .known_hosts
            .as_deref()
            .ok_or("missing recovery host key")?;
        if !path.is_file() || path.metadata()?.len() > 4096 {
            return Err(format!("check the card key at {}", path.display()).into());
        }
        let mut source = File::open(path)?.take(4097);
        let copy = env::temp_dir().join(format!(
            "pctl-pin-{}-{}",
            std::process::id(),
            crate::logs::now_ms()
        ));
        let mut file = File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&copy)?;
        let snapshot = Self(copy);
        io::copy(&mut source, &mut file)?;
        verify_card_key(device, &snapshot.0)?;
        Ok(snapshot)
    }
}

pub fn verify_card_key(device: &Device, path: &Path) -> Result<()> {
    let current = validate_pin(path)?;
    if device.recovery_fingerprint.as_deref() != Some(&current) {
        return Err(format!(
            "recovery key for {0} changed. Verify the new key independently before running pctl hosts add {0} --update --known-hosts FILE", device.name
        ).into());
    }
    Ok(())
}

pub fn run_managed(
    device: &Device,
    action: Action<'_>,
    stdout: Output<'_>,
    stderr: impl Write + Send,
    warn: impl Fn(String) + Sync,
) -> Result<Report> {
    device.validate()?;
    let host = device.recovery.as_deref().ok_or_else(|| {
        format!("{} has no recovery address. Check UART and update the device with pctl hosts add --help",device.name)
    })?;
    let snapshot = CardPin::snapshot(device)?;
    let mut command = ssh(host, action.connect_seconds())?;
    // A registered card must match its own pin, even when other cards use the same IP.
    command.args([
        "-oGlobalKnownHostsFile=none",
        "-oVerifyHostKeyDNS=no",
        "-oKnownHostsCommand=none",
        "-oUpdateHostKeys=no",
    ]);
    pin(&mut command, &snapshot.0)?;
    if let Some(identity) = device.recovery_identity() {
        crate::set_identity(&mut command, identity)?;
    }
    execute(command, host, action, stdout, stderr, warn)
}

fn execute(
    ssh: Command,
    host: &str,
    action: Action<'_>,
    stdout: Output<'_>,
    stderr: impl Write + Send,
    warn: impl Fn(String) + Sync,
) -> Result<Report> {
    let warn = &warn;
    let (verb, kernel) = match action {
        Action::Status => ("status", None),
        Action::Deploy(path) => ("deploy", Some(path)),
        Action::Boot => ("boot", None),
        Action::Rollback => ("rollback", None),
    };

    // An unavailable local journal must never change a recovery command's result.
    let journal = Journal::open()
        .inspect_err(|error| warn(format!("cannot open log: {error}")))
        .ok();
    let record = |message: &str| {
        if let Some(journal) = &journal
            && let Err(error) = journal.status(&format!("{verb} {host}: {message}"))
        {
            warn(format!("cannot write log: {error}"));
        }
    };
    record("started");
    let result = start(ssh, host, verb, kernel, record)
        .and_then(|child| receive(child, action, stdout, stderr, record, warn));
    match &result {
        Ok(report) if report.status.success() => record("completed"),
        Ok(report) => record(&format!("failed ({})", report.status)),
        Err(error) => record(&format!("failed: {error}")),
    }
    result
}

fn receive(
    mut child: Child,
    action: Action<'_>,
    stdout: Output<'_>,
    mut stderr: impl Write + Send,
    record: impl Fn(&str) + Sync,
    warn: &(impl Fn(String) + Sync),
) -> Result<Report> {
    let mut response = Vec::new();
    let mut failure = None;
    let (stdout, mut streaming) = match stdout {
        Output::Stream(writer) => (writer, true),
        Output::Unrecognized(writer) => (writer, false),
    };
    // The handler emits at most four short lines. Also bound buffering for
    // unexpected replies and switch to passthrough without losing their prefix.
    const LIMIT: usize = 4096;
    let send = |bytes: &[u8]| {
        if response.len() < LIMIT {
            response.extend_from_slice(bytes);
            if !streaming {
                if response.len() < LIMIT {
                    return Ok(());
                }
                streaming = true;
                return forward(stdout, &response);
            }
        }
        forward(stdout, bytes)
    };
    // Drain both pipes concurrently. SSH shares stderr with the recovery handler.
    let stream = child.stdout.take().unwrap();
    let diagnostics = child.stderr.take().unwrap();
    let (received, status) = thread::scope(|scope| {
        let deadline = matches!(action, Action::Status).then(|| {
            scope.spawn(|| {
                inspect::wait_for_status(&mut child, "Linux recovery", inspect::RECOVERY_LIMIT)
            })
        });
        scope.spawn(|| {
            let inspect = |line: &str| {
                if let Some(reason) = recovery_failure(line) {
                    record(line);
                    failure = Some(reason);
                } else if failure.is_none() {
                    failure = SshFailure::classify(line).map(Failure::Ssh);
                }
            };
            let send = |bytes: &[u8]| forward(&mut stderr, bytes);
            if let Err(error) = relay(diagnostics, send, inspect, warn) {
                warn(format!("cannot read SSH stderr: {error}"));
            }
        });
        let received = relay(stream, send, &record, warn);
        (received, deadline.map(|handle| handle.join().unwrap()))
    });
    if let Err(error) = &received {
        warn(format!("cannot read SSH stdout: {error}"));
    }
    let status = status.unwrap_or_else(|| child.wait());
    let outcome = match &status {
        Ok(status) if !status.success() => {
            let checksum = response
                .split(|&b| b == b'\n')
                .any(|line| matches!(line, b"pctl-a.img: FAILED" | b"pctl-b.img: FAILED"));
            Outcome::Failed(failure.unwrap_or(if checksum {
                Failure::Checksum
            } else {
                Failure::Other
            }))
        }
        Ok(_) if received.is_ok() && response.len() < LIMIT => {
            confirmation(action, &response).unwrap_or(Outcome::Unrecognized)
        }
        _ => Outcome::Unrecognized,
    };
    if !streaming
        && matches!(outcome, Outcome::Failed(_) | Outcome::Unrecognized)
        && let Err(error) = forward(stdout, &response)
    {
        warn(format!("cannot write SSH output: {error}"));
    }
    Ok(Report {
        status: status?,
        outcome,
    })
}

fn start(
    mut ssh: Command,
    host: &str,
    verb: &str,
    kernel: Option<&Path>,
    record: impl Fn(&str),
) -> Result<Child> {
    ssh.arg(format!("root@{host}"))
        .args(["/usr/local/sbin/pctl-recovery", verb]);
    if let Some(path) = kernel {
        let (image, hash) = deployment(path)?;
        record(&format!("SHA-256 {hash}"));
        ssh.arg(hash).stdin(image);
    } else {
        ssh.stdin(Stdio::null());
    }
    ssh.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("cannot run {}: {err}", host::SSH).into())
}

// Only persist the fixed fail() messages from recovery/pctl-recovery. Local
// OpenSSH diagnostics can contain private host and identity information.
fn recovery_failure(line: &str) -> Option<Failure> {
    Some(match line {
        "Use pctl"
        | "Unexpected argument"
        | "Expected a SHA-256 digest"
        | "Invalid digest"
        | "Unknown pctl command" => Failure::Protocol,
        "Recovery busy" => Failure::Busy,
        "Unexpected BOOT files" => Failure::BootFiles,
        "Unknown tryboot selection" => Failure::Selection,
        "Image exceeds 256 MiB" => Failure::TooLarge,
        "Missing arm64 header" => Failure::Header,
        _ => return None,
    })
}

fn forward(output: &mut dyn Write, bytes: &[u8]) -> io::Result<()> {
    output.write_all(bytes)?;
    output.flush()
}

// Offer bytes to the client immediately. Only the journal waits for a line boundary.
fn relay(
    mut pipe: impl Read,
    mut send: impl FnMut(&[u8]) -> io::Result<()>,
    mut record: impl FnMut(&str),
    warn: &impl Fn(String),
) -> io::Result<()> {
    let mut buffer = [0; 4096];
    let mut pending = Vec::new();
    let mut writable = true;
    loop {
        let count = match pipe.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        let chunk = &buffer[..count];
        if writable && let Err(error) = send(chunk) {
            warn(format!("cannot write SSH output: {error}"));
            writable = false;
        }
        for part in chunk.split_inclusive(|&byte| byte == b'\n') {
            pending.extend_from_slice(part);
            if part.ends_with(b"\n") || pending.len() >= 16 * 1024 {
                record(String::from_utf8_lossy(&pending).trim_end_matches(['\r', '\n']));
                pending.clear();
            }
        }
    }
    if !pending.is_empty() {
        record(&String::from_utf8_lossy(&pending));
    }
    Ok(())
}
