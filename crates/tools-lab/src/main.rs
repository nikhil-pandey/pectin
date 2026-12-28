#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use std::env;
use std::error::Error;
use std::fs::File;
use std::io::Seek;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

const USAGE: &str = "Usage: pctl status HOST
       pctl deploy HOST KERNEL
       pctl boot HOST
       pctl rollback HOST";

fn deployment(path: &Path) -> Result<(File, String), Box<dyn Error>> {
    let mut image = File::open(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let metadata = image.metadata()?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err("KERNEL must be a nonempty regular file".into());
    }

    let output = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .stdin(image.try_clone()?)
        .stderr(Stdio::inherit())
        .output()?;
    if !output.status.success() {
        return Err(format!("shasum failed with {}", output.status).into());
    }
    let hash = std::str::from_utf8(&output.stdout)?
        .split_ascii_whitespace()
        .next()
        .ok_or("missing SHA-256 digest")?;
    if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("invalid SHA-256 digest".into());
    }
    // The descriptor passed to shasum shares the file offset with image.
    image.rewind()?;
    Ok((image, hash.to_owned()))
}

fn run() -> Result<ExitCode, Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let verb = args.next().ok_or(USAGE)?;
    let verb = verb.to_str().ok_or(USAGE)?;
    if matches!(verb, "--help" | "-h") {
        println!("{USAGE}");
        return Ok(ExitCode::SUCCESS);
    }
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

    let mut ssh = Command::new("/usr/bin/ssh");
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
        let (image, hash) = deployment(Path::new(&path))?;
        ssh.arg(hash).stdin(image);
    } else {
        ssh.stdin(Stdio::null());
    }
    let status = ssh.status()?;
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
}

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("pctl: {error}");
        ExitCode::FAILURE
    })
}
