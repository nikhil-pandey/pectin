//! Linux controller utilities and USB serial discovery through sysfs.
use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Result;
use crate::uart::{PROBE_PRODUCT, PROBE_VENDOR, Port};

pub const LSOF: &str = "lsof";
pub const SSH: &str = "ssh";
pub const STTY: &str = "stty";

pub fn log_dir() -> Result<PathBuf> {
    if let Some(state) = env::var_os("XDG_STATE_HOME").map(PathBuf::from)
        && state.is_absolute()
    {
        return Ok(state.join("pectin"));
    }
    let home = env::var_os("HOME")
        .filter(|path| !path.is_empty())
        .ok_or("missing HOME")?;
    Ok(PathBuf::from(home).join(".local/state/pectin"))
}

pub fn sha256() -> Command {
    Command::new("sha256sum")
}

pub fn probes() -> Result<Vec<Port>> {
    let mut ports = Vec::new();
    for entry in fs::read_dir("/sys/class/tty")? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| name.starts_with("ttyACM")) else {
            continue;
        };
        match probe(&entry.path(), name) {
            Ok(Some(port)) => ports.push(port),
            Ok(None) => {}
            // A USB device can disappear during enumeration.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    ports.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(ports)
}

fn probe(tty: &Path, name: &str) -> io::Result<Option<Port>> {
    // USB topology varies with hubs. Stop at the first USB device, even if
    // it is unrelated, so a parent hub cannot supply the identity.
    let device = tty.canonicalize()?;
    for parent in device.ancestors() {
        if !parent.join("idVendor").try_exists()? {
            continue;
        }
        let id = |field: &str| -> io::Result<Option<u16>> {
            let value = fs::read_to_string(parent.join(field))?;
            Ok(u16::from_str_radix(value.trim(), 16).ok())
        };
        if id("idVendor")? != Some(PROBE_VENDOR) || id("idProduct")? != Some(PROBE_PRODUCT) {
            return Ok(None);
        }
        let path = format!("/dev/{name}");
        if !Path::new(&path).try_exists()? {
            return Ok(None);
        }
        let serial = match fs::read_to_string(parent.join("serial")) {
            Ok(value) if !value.trim().is_empty() => Some(value.trim().to_owned()),
            Ok(_) => None,
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        return Ok(Some(Port { path, serial }));
    }
    Ok(None)
}
