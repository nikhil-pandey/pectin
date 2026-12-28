#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
mod host;
mod logs;
mod uart;

use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::thread;

use logs::Journal;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const USAGE: &str = r#"Usage: pctl COMMAND [OPTIONS]

On the controller
  logs [-f]            Show UART, recovery commands and notes together
  mark "TEXT"          Add a timestamped note
  uart list            List connected Debug Probes and their readers
  uart capture [PORT]  Record UART in the foreground

Over recovery SSH
  status HOST          Check the card and selected kernel
  deploy HOST KERNEL   Stage and verify a trial kernel
  boot HOST            Request one trial boot
  rollback HOST        Select the original kernel for the next trial

Run pctl logs -f to follow a boot. See pctl logs --help for filters."#;

const UART_HELP: &str = "Usage: pctl uart list
       pctl uart capture [PORT]

Use the port shown by pctl uart list when several probes are connected.
Capture records UART until Ctrl-C. View it in another pane with pctl logs -f.
With one idle probe, pctl logs -f handles both capture and display.";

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

fn run() -> Result<ExitCode> {
    let mut args = env::args_os().skip(1).peekable();
    let verb = args.next().ok_or(USAGE)?;
    let verb = verb.to_str().ok_or(USAGE)?;
    if matches!(
        args.peek().and_then(|arg| arg.to_str()),
        Some("--help" | "-h")
    ) {
        let help = match verb {
            "logs" => logs::HELP,
            "uart" => UART_HELP,
            _ => USAGE,
        };
        println!("{help}");
        return Ok(ExitCode::SUCCESS);
    }
    match verb {
        "--help" | "-h" => println!("{USAGE}"),
        "logs" => logs::run(args)?,
        "mark" => {
            let message = args.next().ok_or(USAGE)?;
            let message = message.to_str().ok_or("invalid marker")?;
            if message.trim().is_empty() || args.next().is_some() {
                return Err(USAGE.into());
            }
            Journal::open()?.record("mark", message)?;
        }
        "uart" => {
            let action = args.next().ok_or(UART_HELP)?;
            let port = args.next();
            if matches!(
                port.as_ref().and_then(|arg| arg.to_str()),
                Some("--help" | "-h")
            ) {
                println!("{UART_HELP}");
                return Ok(ExitCode::SUCCESS);
            }
            match (action.to_str(), port, args.next()) {
                (Some("list"), None, None) => uart::list()?,
                (Some("capture"), None, None) => uart::run(None)?,
                (Some("capture"), Some(path), None) => {
                    uart::run(Some(path.to_str().ok_or(USAGE)?))?
                }
                _ => return Err(UART_HELP.into()),
            }
        }
        "status" | "boot" | "rollback" | "deploy" => return recovery(verb, args),
        _ => return Err(USAGE.into()),
    }
    Ok(ExitCode::SUCCESS)
}

fn recovery(verb: &str, mut args: impl Iterator<Item = OsString>) -> Result<ExitCode> {
    let host = args.next().ok_or(USAGE)?;
    let host = host.to_str().ok_or("invalid host")?;
    if host.is_empty()
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-_:".contains(&c))
    {
        return Err("expected a hostname or IP address".into());
    }
    let kernel = match (verb, args.next(), args.next()) {
        ("status" | "boot" | "rollback", None, None) => None,
        ("deploy", Some(path), None) => Some(path),
        _ => return Err(USAGE.into()),
    };

    // An unavailable local journal must never change a recovery command's result.
    let journal = Journal::open()
        .inspect_err(|error| eprintln!("pctl: cannot open log: {error}"))
        .ok();
    let record = |message: &str| {
        if let Some(journal) = &journal
            && let Err(error) = journal.record("pctl", &format!("{verb} {host}: {message}"))
        {
            eprintln!("pctl: cannot write log: {error}");
        }
    };
    record("started");
    match execute(verb, host, kernel.as_deref().map(Path::new), &record) {
        Ok(status) => {
            if status.success() {
                record("completed");
            } else {
                record(&format!("failed ({status})"));
            }
            Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
        }
        Err(error) => {
            record(&format!("failed: {error}"));
            Err(error)
        }
    }
}

fn execute(
    verb: &str,
    host: &str,
    kernel: Option<&Path>,
    record: &(impl Fn(&str) + Sync),
) -> Result<std::process::ExitStatus> {
    let mut ssh = Command::new(host::SSH);
    ssh.args([
        "-T",
        "-S",
        "none",
        "-oBatchMode=yes",
        "-oConnectTimeout=10",
        "-oIdentitiesOnly=yes",
        "-oClearAllForwardings=yes",
        "-oStrictHostKeyChecking=yes",
    ]);
    if let Some(path) = env::var_os("PCTL_KNOWN_HOSTS") {
        let path = path.to_str().ok_or("invalid PCTL_KNOWN_HOSTS")?;
        if path.is_empty() || path.contains(['"', '\\', '\n', '\r']) {
            return Err("invalid PCTL_KNOWN_HOSTS".into());
        }
        ssh.arg("-oHostKeyAlias=pctl-recovery")
            .arg(format!("-oUserKnownHostsFile=\"{path}\""));
    }
    ssh.arg(format!("root@{host}"))
        .args(["/usr/local/sbin/pctl-recovery", verb]);
    if let Some(path) = kernel {
        let (image, hash) = deployment(path)?;
        record(&format!("SHA-256 {hash}"));
        ssh.arg(hash).stdin(image);
    } else {
        ssh.stdin(Stdio::null());
    }
    let mut child = ssh
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("cannot run {}: {err}", host::SSH))?;
    // Drain both pipes concurrently. SSH shares stderr with the recovery handler.
    thread::scope(|scope| {
        if let Some(pipe) = child.stderr.take() {
            scope.spawn(move || {
                if let Err(error) = relay(pipe, io::stderr(), &|line| {
                    if recovery_failure(line) {
                        record(line);
                    }
                }) {
                    eprintln!("pctl: cannot read SSH stderr: {error}");
                }
            });
        }
        if let Some(pipe) = child.stdout.take()
            && let Err(error) = relay(pipe, io::stdout(), record)
        {
            eprintln!("pctl: cannot read SSH stdout: {error}");
        }
    });
    Ok(child.wait()?)
}

// Only persist the fixed fail() messages from recovery/pctl-recovery. Local
// OpenSSH diagnostics can contain private host and identity information.
fn recovery_failure(line: &str) -> bool {
    matches!(
        line,
        "Use pctl"
            | "Unexpected argument"
            | "Expected a SHA-256 digest"
            | "Invalid digest"
            | "Unknown pctl command"
            | "Recovery busy"
            | "Unexpected BOOT files"
            | "Unknown tryboot selection"
            | "Image exceeds 256 MiB"
            | "Missing arm64 header"
    )
}

// Forward bytes immediately. Only the journal waits for a line boundary.
fn relay(mut pipe: impl Read, mut output: impl Write, record: &impl Fn(&str)) -> io::Result<()> {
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
        if writable && let Err(error) = output.write_all(chunk).and_then(|()| output.flush()) {
            eprintln!("pctl: cannot write SSH output: {error}");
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

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("pctl: {error}");
        ExitCode::FAILURE
    })
}
