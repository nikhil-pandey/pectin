//! Read-only identification of the running OS at a managed Pi's SSH endpoints.
use std::io::{self, Read, Write};
use std::process::{Child, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::inventory::{Device, Observation};
use crate::recovery::{self, Action, Failure, Outcome, Output};
use crate::{Result, Sample, SshFailure, logs::now_ms, macos_ssh};

// OpenSSH can spend ConnectTimeout on each address a hostname resolves to.
// Allow several addresses, then cap the whole SSH exchange including the query.
pub(crate) const CONNECT_SECONDS: u32 = 2;
const MACOS_LIMIT: Duration = Duration::from_secs(8);
// Recovery checksums the original and selected images on the SD card.
pub const RECOVERY_LIMIT: Duration = Duration::from_secs(30);

/// Call with both pipes being drained concurrently. Only read-only checks
/// may terminate an SSH session on a deadline.
pub(crate) fn wait_for_status(
    child: &mut Child,
    system: &str,
    limit: Duration,
) -> io::Result<ExitStatus> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        let remaining = limit.saturating_sub(start.elapsed());
        if remaining.is_zero() {
            let _ = child.kill();
            child.wait()?;
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!(
                    "{system} status timed out after {}s. Check the Pi’s network and current boot with pctl logs -f",
                    limit.as_secs()
                ),
            ));
        }
        thread::sleep(remaining.min(Duration::from_millis(25)));
    }
}

pub enum Status {
    MacOs {
        version: String,
        build: String,
        model: String,
        memory_bytes: u64,
        uptime: Option<Duration>,
        temperature_c: Option<f64>,
        time_ms: u64,
    },
    Recovery {
        image: &'static str,
        available: String,
        time_ms: u64,
    },
}

impl Status {
    pub fn observation(&self) -> Observation {
        match self {
            Self::MacOs {
                model,
                version,
                time_ms,
                ..
            } => Observation {
                environment: "macOS".into(),
                model: Some(model.clone()),
                os_version: Some(version.clone()),
                time_ms: *time_ms,
            },
            Self::Recovery { time_ms, .. } => Observation {
                environment: "Recovery".into(),
                model: None,
                os_version: None,
                time_ms: *time_ms,
            },
        }
    }
}

/// The two systems can share a lease but have independent, pinned SSH identities.
/// A denied login ends the check, even if a second endpoint is configured.
pub fn check(device: &Device, mut checking: impl FnMut(&str, &str, Duration)) -> Result<Status> {
    device.validate()?;
    let Some(destination) = device.macos.as_deref() else {
        return recovery_status(device, &mut checking);
    };
    checking("macOS", destination, MACOS_LIMIT);
    let error = match macos_status(device, destination) {
        Ok(status) => return Ok(status),
        Err(error) => error,
    };
    let reason = error.downcast_ref::<SshFailure>();
    if device.recovery.is_some()
        && (matches!(
            reason,
            Some(SshFailure::HostKey | SshFailure::Unreachable | SshFailure::BannerTimeout)
        ) || error
            .downcast_ref::<io::Error>()
            .is_some_and(|e| e.kind() == io::ErrorKind::TimedOut))
    {
        return recovery_status(device, &mut checking)
            .map_err(|other| format!("macOS ({destination}) — {error}. {other}").into());
    }
    Err(error)
}

// Only the stock macOS identity tools are required. Uptime uses the Pi's clock
// for both timestamps. A missing sensor or product name is normal during startup.
const MACOS_QUERY: &[u8] = br#"export LC_ALL=C
/usr/bin/sw_vers || exit 1
/usr/sbin/sysctl hw.model hw.memsize || exit 1
/usr/sbin/sysctl kern.boottime
/bin/date '+now: %s'
/usr/sbin/ioreg -p IODeviceTree -n product -r -d 1 -l -w0 | /usr/bin/grep '"product-name"'
/usr/sbin/ioreg -r -c IOPlatformExpert -d 1 -l -w0 | /usr/bin/grep -E '"Pi5SoCTemperature(MilliC|Valid)"'
exit 0
"#;

fn macos_status(device: &Device, destination: &str) -> Result<Status> {
    let mut ssh = macos_ssh(
        destination,
        device.config.as_deref(),
        device.identity.as_deref(),
        CONNECT_SECONDS,
    )?;
    let host = destination.rsplit('@').next().unwrap();
    let mut child = ssh
        .args([host, "/bin/sh", "-s"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot start SSH for {destination} ({error})"))?;
    let sent = child.stdin.take().unwrap().write_all(MACOS_QUERY);
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let mut response = Vec::new();
    let mut diagnostics = Vec::new();
    let status = thread::scope(|scope| {
        let out = scope.spawn(|| stdout.read_to_end(&mut response));
        let err = scope.spawn(|| stderr.read_to_end(&mut diagnostics));
        let status = wait_for_status(&mut child, "macOS", MACOS_LIMIT)?;
        out.join().unwrap()?;
        err.join().unwrap()?;
        Ok::<_, io::Error>(status)
    })?;
    if !status.success() {
        let diagnostics = String::from_utf8_lossy(&diagnostics);
        if let Some(reason) = diagnostics.lines().find_map(SshFailure::classify) {
            return Err(reason.into());
        }
        return Err(format!(
            "macOS status failed for {destination} ({}). Check Remote Login and the SSH configuration",
            status
        ).into());
    }
    sent?;
    parse_macos(std::str::from_utf8(&response)?)
}

fn parse_macos(response: &str) -> Result<Status> {
    let field = |prefix: &str| {
        response
            .lines()
            .find_map(|line| line.strip_prefix(prefix))
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    if field("ProductName:") != Some("macOS") {
        return Err(
            "could not confirm macOS with sw_vers. Check the device's SSH destination".into(),
        );
    }
    let mut sample = Sample::default();
    for line in response.lines().map(str::trim) {
        sample.identity_line(line);
    }
    sample.registry(response, &mut Vec::new());
    let boot = field("kern.boottime:")
        .and_then(|line| line.strip_prefix("{ sec = "))
        .and_then(|value| value.split_once(','))
        .and_then(|(seconds, _)| seconds.parse::<u64>().ok());
    let now = field("now:").and_then(|value| value.parse::<u64>().ok());
    let uptime = now.zip(boot).and_then(|(now, boot)| now.checked_sub(boot));
    Ok(Status::MacOs {
        version: field("ProductVersion:")
            .ok_or("missing macOS version")?
            .to_owned(),
        build: field("BuildVersion:")
            .ok_or("missing macOS build")?
            .to_owned(),
        model: sample
            .model
            .filter(|s| !s.is_empty())
            .ok_or("missing hardware model")?,
        memory_bytes: sample
            .memory_bytes
            .filter(|&n| n > 0)
            .ok_or("missing memory size")?,
        uptime: uptime.map(Duration::from_secs),
        temperature_c: sample.temperature_c,
        time_ms: now_ms(),
    })
}

fn recovery_status(
    device: &Device,
    checking: &mut impl FnMut(&str, &str, Duration),
) -> Result<Status> {
    let host = device.recovery.as_deref().ok_or_else(|| {
        if device.is_empty(){
            format!("no connection saved yet. Resume with pctl init {}",device.name)
        }else if device.known_hosts.is_some() {
            format!("use the current address from UART with pctl hosts add {} --update --recovery ADDRESS",device.name)
        } else {
            format!("{} only has a Debug Probe. Use pctl uart capture {}",device.name,device.name)
        }
    })?;
    checking("Linux recovery", host, RECOVERY_LIMIT);
    let report = recovery::run_managed(
        device,
        Action::Status,
        Output::Unrecognized(&mut io::sink()),
        io::sink(),
        |_| {},
    )?;
    let problem = match report.outcome {
        Outcome::Status { image, available } if report.status.success() => {
            return Ok(Status::Recovery {
                image,
                available,
                time_ms: now_ms(),
            });
        }
        Outcome::Failed(Failure::Ssh(SshFailure::HostKey)) => {
            "SSH could not verify the recovery host key. Check this card's known_hosts file"
        }
        Outcome::Failed(Failure::Ssh(SshFailure::Login)) => {
            "SSH login failed. Check the controller identity authorized for this card"
        }
        Outcome::Failed(Failure::Ssh(SshFailure::BannerTimeout)) => {
            "Connected, but the SSH greeting timed out. Check boot progress with pctl logs -f"
        }
        Outcome::Failed(Failure::Ssh(SshFailure::Unreachable)) => {
            "SSH could not reach recovery. Check the latest address with pctl logs -f"
        }
        Outcome::Failed(Failure::Busy) => "wait for the other recovery command to finish",
        Outcome::Failed(Failure::BootFiles) => "BOOT verification failed. Check the card backup",
        Outcome::Failed(Failure::Selection) => "unknown trial selection. Check tryboot.txt",
        Outcome::Failed(Failure::Checksum) => "kernel verification failed. Check the image digest",
        _ => "could not verify recovery status. Check the current boot with pctl logs -f",
    };
    Err(format!("Recovery ({host}) — {problem}").into())
}
