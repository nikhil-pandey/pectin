//! Controller operations shared by pctl and other local clients.
#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
mod host;
pub mod hosts;
pub mod logs;
mod monitor;
pub mod recovery;
pub mod uart;

use std::error::Error;
use std::process::Command;

pub use monitor::{Process, Residency, Sample, monitor, validate_timing};

pub type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

pub fn validate_recovery_host(destination: &str) -> Result<()> {
    if destination.contains('@') {
        return Err("use the recovery address alone. pctl supplies the recovery login".into());
    }
    if destination.is_empty()
        || destination.starts_with('-')
        || !destination
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_:".contains(&byte))
    {
        return Err("expected an SSH alias, hostname or IP address".into());
    }
    Ok(())
}

pub fn validate_monitor_host(destination: &str) -> Result<()> {
    let Some((user, host)) = destination.split_once('@') else {
        return validate_recovery_host(destination);
    };
    if user.is_empty()
        || user.starts_with('-')
        || !user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        || validate_recovery_host(host).is_err()
    {
        return Err("use one macOS login and host, e.g. alex@pi.local".into());
    }
    Ok(())
}

/// Known OpenSSH diagnostics. An unknown error does not prove a connection failed
/// before a remote operation ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SshFailure {
    HostKey,
    Login,
    Unreachable,
}

impl std::fmt::Display for SshFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::HostKey => "SSH could not verify the host key",
            Self::Login => "SSH login failed",
            Self::Unreachable => "SSH could not reach the host",
        })
    }
}

impl Error for SshFailure {}

impl SshFailure {
    pub fn classify(line: &str) -> Option<Self> {
        if line.contains("Host key verification failed")
            || line.contains("REMOTE HOST IDENTIFICATION HAS CHANGED")
        {
            Some(Self::HostKey)
        } else if line.contains("Permission denied (") {
            Some(Self::Login)
        } else if line.starts_with("ssh: Could not resolve hostname ")
            || line.starts_with("ssh: connect to host ")
        {
            Some(Self::Unreachable)
        } else {
            None
        }
    }
}

fn ssh(destination: &str) -> Result<Command> {
    validate_recovery_host(destination)?;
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
    Ok(ssh)
}
