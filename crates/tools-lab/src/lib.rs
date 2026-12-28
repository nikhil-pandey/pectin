//! Controller operations shared by pctl and other local clients.
#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

pub mod bonjour;
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
mod host;
pub mod hosts;
pub mod inspect;
pub mod inventory;
pub mod logs;
mod monitor;
pub mod recovery;
pub mod uart;

use std::error::Error;
use std::path::Path;
use std::process::Command;
use std::process::ExitStatus;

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
    BannerTimeout,
    Unreachable,
}

impl std::fmt::Display for SshFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::HostKey => "SSH could not verify the host key",
            Self::Login => "SSH login failed",
            Self::BannerTimeout => {
                "Connected, but the SSH server did not send its greeting in time"
            }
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
        } else if line.starts_with("Connection timed out during banner exchange") {
            Some(Self::BannerTimeout)
        } else if line.starts_with("ssh: Could not resolve hostname ")
            || line.starts_with("ssh: connect to host ")
        {
            Some(Self::Unreachable)
        } else {
            None
        }
    }
}

fn set_identity(command: &mut Command, key: &Path) -> Result<()> {
    if !key.is_file() {
        return Err(format!("missing SSH identity at {}", key.display()).into());
    }
    std::fs::File::open(key)
        .map_err(|e| format!("cannot read SSH identity {} ({e})", key.display()))?;
    command.arg("-i").arg(key);
    Ok(())
}

fn macos_ssh(
    destination: &str,
    config: Option<&Path>,
    identity: Option<&Path>,
    connect_seconds: u32,
) -> Result<Command> {
    validate_monitor_host(destination)?;
    let (user, host) = destination
        .split_once('@')
        .map_or((None, destination), |(user, host)| (Some(user), host));
    let mut command = ssh(host, connect_seconds)?;
    if let Some(user) = user {
        command.arg("-l").arg(user);
    }
    if let Some(config) = config {
        command.arg("-F").arg(config);
    } else if let Some(key) = identity {
        set_identity(&mut command, key)?;
    }
    Ok(command)
}

/// Keep shell I/O on the user's terminal and use the same host trust as monitoring.
pub fn shell(device: &inventory::Device) -> Result<ExitStatus> {
    device.validate()?;
    let login = device
        .macos
        .as_deref()
        .ok_or("this device has no macOS login")?;
    let mut command = macos_ssh(
        login,
        device.config.as_deref(),
        device.identity.as_deref(),
        SSH_CONNECT_SECONDS,
    )?;
    Ok(command
        .arg("-t")
        .arg(login.rsplit('@').next().unwrap())
        .status()?)
}

/// Names and locations used by the actual controller operations.
pub fn controller_tools() -> [&'static str; 5] {
    [
        host::SSH,
        host::LSOF,
        host::STTY,
        if cfg!(target_os = "macos") {
            "/usr/bin/ssh-keygen"
        } else {
            "ssh-keygen"
        },
        if cfg!(target_os = "macos") {
            "/usr/bin/shasum"
        } else {
            "sha256sum"
        },
    ]
}

const SSH_CONNECT_SECONDS: u32 = 10;

fn ssh(destination: &str, connect_seconds: u32) -> Result<Command> {
    validate_recovery_host(destination)?;
    let mut ssh = Command::new(host::SSH);
    ssh.arg(format!("-oConnectTimeout={connect_seconds}"))
        .args([
            "-T",
            "-S",
            "none",
            "-oBatchMode=yes",
            "-oConnectionAttempts=1",
            "-oServerAliveInterval=10",
            "-oServerAliveCountMax=3",
            "-oIdentitiesOnly=yes",
            "-oClearAllForwardings=yes",
            "-oStrictHostKeyChecking=yes",
        ]);
    Ok(ssh)
}
