//! macOS controller utilities and I/O Registry discovery.
use std::env;
use std::path::PathBuf;
use std::process::Command;

use crate::Result;
use crate::uart::{PROBE_PRODUCT, PROBE_VENDOR, Port};

pub const LSOF: &str = "/usr/sbin/lsof";
pub const SSH: &str = "/usr/bin/ssh";
pub const STTY: &str = "/bin/stty";

pub fn log_dir() -> Result<PathBuf> {
    let home = env::var_os("HOME")
        .filter(|path| !path.is_empty())
        .ok_or("missing HOME")?;
    Ok(PathBuf::from(home).join("Library/Logs/Pectin"))
}

pub fn sha256() -> Command {
    let mut command = Command::new("/usr/bin/shasum");
    command.args(["-a", "256"]);
    command
}

// Read the USB device and its IOSerialBSDClient child together. The callout
// suffix alone identifies neither the device model nor a particular probe.
pub fn probes() -> Result<Vec<Port>> {
    let output = Command::new("/usr/sbin/ioreg")
        .args(["-r", "-c", "IOUSBHostDevice", "-l", "-w", "0"])
        .output()?;
    if !output.status.success() {
        return Err(format!("ioreg failed with {}", output.status).into());
    }
    let tree = String::from_utf8_lossy(&output.stdout);
    let mut ports = Vec::new();
    for device in tree.split("<class IOUSBHostDevice,").skip(1) {
        let property = |key: &str| {
            device.lines().find_map(|line| {
                let (name, value) = line.trim_start_matches([' ', '|']).split_once(" = ")?;
                (name.trim_matches('"') == key).then(|| value.trim_matches('"'))
            })
        };
        if property("idVendor").and_then(|s| s.parse().ok()) == Some(PROBE_VENDOR)
            && property("idProduct").and_then(|s| s.parse().ok()) == Some(PROBE_PRODUCT)
            && let Some(path) = property("IOCalloutDevice")
            && path.starts_with("/dev/cu.")
        {
            ports.push(Port {
                path: path.to_owned(),
                serial: property("USB Serial Number")
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned),
            });
        }
    }
    ports.sort_by(|a, b| a.path.cmp(&b.path));
    ports.dedup_by(|a, b| a.path == b.path);
    Ok(ports)
}
