//! Choose saved Pis and present the controller's local inventory.
use std::env;
use std::io::Write;
use std::net::IpAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use pectin_tools_lab::{
    Result, controller_tools, hosts, inspect,
    inventory::{Device, Inventory, Observation},
    logs::{now_ms, recovery_addresses},
    uart,
};

use crate::output::{self, BOLD, DIM, GOOD, LABEL, WARNING, escape};

pub fn lookup(host: &str) -> Result<Option<Device>> {
    if host.contains(['@', ':'])
        || host.parse::<IpAddr>().is_ok()
        || !host.starts_with(|c: char| c.is_ascii_alphanumeric())
    {
        return Ok(None);
    }
    Inventory::open()?.get(host)
}

pub fn saved(name: Option<&str>) -> Result<Device> {
    let inventory = Inventory::open()?;
    if let Some(name) = name {
        return inventory.get(name)?.ok_or_else(|| {
            format!("unknown Pi '{name}'. Run pctl hosts to list saved names").into()
        });
    }
    let mut devices = inventory.list()?;
    match devices.len() {
        0 => {
            Err("no saved Pis. Run pctl init or pctl hosts add bench --macos alex@pi.local".into())
        }
        1 => Ok(devices.remove(0)),
        _ => Err("more than one Pi saved. Choose a name from pctl hosts".into()),
    }
}

pub fn monitor_target(host: Option<String>, config: Option<PathBuf>) -> Result<(Device, bool)> {
    let device = match host {
        None if config.is_some() => {
            return Err(
                "supply the SSH alias to use with -F, e.g. pctl monitor bench -F FILE".into(),
            );
        }
        None => saved(None)?,
        Some(host) => {
            if config.is_none()
                && let Some(device) = lookup(&host)?
            {
                device
            } else {
                let name = host.rsplit('@').next().unwrap().to_owned();
                return Ok((
                    Device {
                        name,
                        macos: Some(host),
                        config,
                        ..Device::default()
                    },
                    false,
                ));
            }
        }
    };
    if device.macos.is_none() {
        return Err(format!(
            "{} has no macOS login. Add one with pctl hosts add {} --update --macos alex@pi.local",
            device.name, device.name
        )
        .into());
    }
    Ok((device, true))
}

fn has_endpoint(device: &Device) -> bool {
    device.macos.is_some() || device.recovery.is_some()
}

pub fn endpoints(device: &Device) -> String {
    if device.is_empty() {
        return format!("Setup pending · pctl init {}", device.name);
    }
    let mut items = Vec::new();
    if let Some(host) = &device.macos {
        items.push(format!("macOS · {host}"));
    }
    if let Some(host) = &device.recovery {
        items.push(format!("Recovery · {host}"));
    } else if device.known_hosts.is_some() {
        items.push("Recovery · awaiting address".to_owned());
    }
    if device.probe.is_some() {
        items.push("Debug Probe".to_owned());
    }
    items.join("    ")
}

fn last_seen(observation: &Observation) -> String {
    let seconds = now_ms().saturating_sub(observation.time_ms) / 1000;
    let age = match seconds {
        0..=59 => "just now".to_owned(),
        60..=3599 => format!("{}m ago", seconds / 60),
        3600..=86399 => format!("{}h ago", seconds / 3600),
        _ => format!("{}d ago", seconds / 86400),
    };
    let os = match &observation.os_version {
        Some(v) => format!("macOS {}", escape(v)),
        None if observation.environment == "Recovery" => "Linux recovery".to_owned(),
        None => escape(&observation.environment),
    };
    format!("{os} · {age}")
}

pub fn list(refresh: bool) -> Result<()> {
    let inventory = Inventory::open()?;
    let devices = inventory.list()?;
    let mut out = output::stdout();
    if devices.is_empty() {
        writeln!(
            out,
            "{BOLD}No Pis saved yet.{BOLD:#}\n\n  {LABEL}pctl init{LABEL:#}       Set up your first Pi\n  {LABEL}pctl discover{LABEL:#}   Look for local SSH aliases and recorded addresses"
        )?;
        return Ok(());
    }
    writeln!(out, "{BOLD}Saved Pis{BOLD:#}")?;
    let mut checked = 0;
    let mut failures = 0;
    for device in &devices {
        let name = &device.name;
        let mut failure = None;
        let check = refresh && has_endpoint(device);
        if check {
            checked += 1;
            match inspect::check(device, crate::status::checking) {
                Ok(status) => inventory.observe(device, &status.observation())?,
                Err(error) => {
                    failures += 1;
                    failure = Some(error);
                }
            }
        }
        let record = inventory.last_seen(name)?;
        let seen = record
            .as_ref()
            .map(last_seen)
            .unwrap_or_else(|| "No verified status yet".into());
        let model = record
            .as_ref()
            .and_then(|item| item.model.as_deref())
            .map(|model| format!("  ·  {}", escape(model)))
            .unwrap_or_default();
        let indicator = match (check, &failure) {
            (true, None) => format!("{GOOD}●{GOOD:#} "),
            (_, Some(_)) => format!("{WARNING}!{WARNING:#} "),
            _ => String::new(),
        };
        writeln!(out, "\n  {indicator}{BOLD}{name}{BOLD:#}{model}")?;
        writeln!(out, "    {}", endpoints(device))?;
        if let Some(error) = failure {
            writeln!(
                out,
                "    {WARNING}Check failed{WARNING:#}  {}",
                escape(&error.to_string())
            )?;
        }
        if record.is_some() {
            writeln!(out, "    {DIM}Last seen{DIM:#}  {seen}")?;
        } else if has_endpoint(device) {
            writeln!(out, "    {DIM}No verified status yet{DIM:#}")?;
        }
    }
    if failures > 0 {
        return Err(format!("could not verify {failures} of {checked} SSH connections").into());
    }
    if let Some(device) = devices.iter().find(|d| has_endpoint(d)) {
        let command = format!("pctl status {}", device.name);
        writeln!(out, "\n  {LABEL}{command:<20}{LABEL:#}   Check this Pi")?;
        if !refresh {
            writeln!(
                out,
                "  {LABEL}pctl hosts --refresh{LABEL:#}   Check all saved Pis"
            )?;
        }
    }
    Ok(())
}

pub fn show(name: &str) -> Result<()> {
    let device = saved(Some(name))?;
    let mut out = output::stdout();
    writeln!(out, "{BOLD}{}{BOLD:#}", device.name)?;
    if device.is_empty() {
        writeln!(out, "Resume setup with pctl init {}", device.name)?;
        return Ok(());
    }
    let record = Inventory::open()?.last_seen(name)?;
    if let Some(model) = record.as_ref().and_then(|item| item.model.as_deref()) {
        writeln!(out, "{LABEL}Hardware{LABEL:#}     {}", escape(model))?;
    }
    let seen = record
        .as_ref()
        .map(last_seen)
        .unwrap_or_else(|| "No verified status yet".to_owned());
    writeln!(out, "{LABEL}Last seen{LABEL:#}    {seen}")?;
    for (label, value) in [
        ("macOS", Some(device.macos.as_deref().unwrap_or("Not set"))),
        (
            "Recovery",
            Some(
                device
                    .recovery
                    .as_deref()
                    .unwrap_or(if device.known_hosts.is_some() {
                        "Awaiting address"
                    } else {
                        "Not set"
                    }),
            ),
        ),
        ("Probe", device.probe.as_deref()),
        ("Fingerprint", device.recovery_fingerprint.as_deref()),
    ] {
        if let Some(value) = value {
            writeln!(out, "{LABEL}{label:<13}{LABEL:#}{}", escape(value))?;
        }
    }
    if device.macos.is_some() {
        let source = if device.config.is_some() {
            "From SSH config".to_owned()
        } else if let Some(key) = &device.identity {
            escape(&key.to_string_lossy())
        } else {
            "OpenSSH defaults".to_owned()
        };
        writeln!(out, "{LABEL}macOS key{LABEL:#}    {source}")?;
    }
    if device.known_hosts.is_some() {
        let key = device
            .recovery_identity()
            .map(|p| escape(&p.to_string_lossy()))
            .unwrap_or_else(|| "OpenSSH defaults".into());
        writeln!(out, "{LABEL}Recovery key{LABEL:#} {key}")?;
    }
    for (label, path) in [
        ("SSH config", device.config),
        ("Card pin", device.known_hosts),
    ] {
        if let Some(path) = path {
            writeln!(
                out,
                "{LABEL}{label:<13}{LABEL:#}{}",
                escape(&path.to_string_lossy())
            )?;
        }
    }
    Ok(())
}

pub fn config() -> Result<()> {
    let inventory = Inventory::open()?;
    let mut out = output::stdout();
    writeln!(out, "{BOLD}Controller paths{BOLD:#}")?;
    for (label, path) in [
        ("Devices", inventory.config_dir.join("devices.toml")),
        ("Public key", inventory.key_path().with_extension("pub")),
        ("Last seen", inventory.state_dir.join("last_seen.toml")),
        ("Journal", inventory.state_dir.join("events.jsonl")),
    ] {
        writeln!(
            out,
            "{LABEL}{label:<13}{LABEL:#}{}",
            escape(&path.to_string_lossy())
        )?;
    }
    Ok(())
}

pub fn installed(tool: &str) -> bool {
    env::split_paths(&env::var_os("PATH").unwrap_or_default()).any(|dir| {
        dir.join(tool)
            .metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    })
}

pub fn doctor(name: Option<&str>, local: bool) -> Result<()> {
    let inventory = Inventory::open()?;
    let devices = inventory.list()?;
    let mut out = output::stdout();
    let os = if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    };
    writeln!(out, "{BOLD}Controller{BOLD:#}  ·  {os}")?;
    let missing: Vec<_> = controller_tools()
        .into_iter()
        .filter(|tool| !installed(tool))
        .collect();
    let mut failed = missing
        .iter()
        .any(|tool| tool.ends_with("ssh") || tool.ends_with("ssh-keygen"));
    if missing.is_empty() {
        writeln!(
            out,
            "  {GOOD}✓{GOOD:#}  SSH, key generation, checksums and serial tools"
        )?;
    } else {
        writeln!(
            out,
            "  {WARNING}!{WARNING:#}  Missing tools · {}",
            missing.join(", ")
        )?;
    }
    writeln!(out, "  {LABEL}·{LABEL:#}  Saved Pis · {}", devices.len())?;
    for device in &devices {
        if name.is_some_and(|n| !device.name.eq_ignore_ascii_case(n)) {
            continue;
        }
        if let Some(pin) = &device.known_hosts
            && let Err(e) = pectin_tools_lab::recovery::verify_card_key(device, pin)
        {
            failed = true;
            writeln!(
                out,
                "  {WARNING}!{WARNING:#}  {} · {}",
                device.name,
                escape(&e.to_string())
            )?;
        }
        let extra =
            if let pectin_tools_lab::inventory::RecoveryKey::File(path) = &device.recovery_key {
                Some(path)
            } else {
                None
            };
        for path in [device.config.as_ref(), device.identity.as_ref(), extra]
            .into_iter()
            .flatten()
        {
            if !path.is_file() || std::fs::File::open(path).is_err() {
                failed = true;
                writeln!(
                    out,
                    "  {WARNING}!{WARNING:#}  {} · cannot read {}",
                    device.name,
                    escape(&path.to_string_lossy())
                )?;
            }
        }
    }
    match uart::ports() {
        Ok(ports) if ports.is_empty() => {
            writeln!(out, "  {DIM}·  No Debug Probe attached (optional){DIM:#}")?
        }
        Ok(ports) => writeln!(out, "  {GOOD}✓{GOOD:#}  Debug Probes · {}", ports.len())?,
        Err(error) => writeln!(
            out,
            "  {WARNING}!{WARNING:#}  UART · {}",
            escape(&error.to_string())
        )?,
    }
    if failed {
        return Err("resolve the controller errors above before connecting".into());
    }
    if devices.is_empty() && name.is_none() {
        writeln!(out, "\nSet up your first Pi with {BOLD}pctl init{BOLD:#}.")?;
    } else if !local {
        if name.is_none() && devices.len() > 1 {
            writeln!(
                out,
                "\nChoose a Pi to check, for example {BOLD}pctl doctor {}{BOLD:#}.",
                devices[0].name
            )?;
        } else {
            writeln!(out)?;
            let device = saved(name)?;
            if has_endpoint(&device) {
                crate::status::run(&inventory, &device)?;
            } else {
                writeln!(out, "{} · {}", device.name, endpoints(&device))?;
            }
        }
    }
    Ok(())
}

pub fn discover(config: Option<&Path>, bonjour: bool) -> Result<()> {
    let mut out = output::stdout();
    writeln!(
        out,
        "{BOLD}Local hints{BOLD:#}  {DIM}·  No SSH connections made{DIM:#}"
    )?;
    match uart::ports() {
        Ok(ports) if ports.is_empty() => writeln!(out, "  No Debug Probe attached")?,
        Ok(ports) => {
            for port in ports {
                writeln!(out, "  Debug Probe · {}", escape(&port.path))?;
            }
        }
        Err(e) => writeln!(out, "  UART unavailable · {}", escape(&e.to_string()))?,
    }
    for (ip, interface) in recovery_addresses()? {
        writeln!(
            out,
            "  Recovery · {ip} ({interface}) · recorded address, verify before use"
        )?;
    }
    if bonjour {
        writeln!(
            out,
            "\n{LABEL}Bonjour{LABEL:#}  {DIM}·  SSH hosts, identity unchecked{DIM:#}"
        )?;
        match pectin_tools_lab::bonjour::ssh_hosts() {
            Ok(names) if names.is_empty() => writeln!(out, "  No SSH hosts advertised")?,
            Ok(names) => {
                for name in names {
                    writeln!(out, "  {}", escape(&name))?;
                }
            }
            Err(e) => writeln!(out, "  {WARNING}{}{WARNING:#}", escape(&e.to_string()))?,
        }
    }
    let aliases = hosts::aliases(config)?;
    if !aliases.is_empty() {
        writeln!(
            out,
            "\n{LABEL}SSH aliases{LABEL:#}  {DIM}·  May include other computers{DIM:#}"
        )?;
        for alias in aliases {
            writeln!(out, "  {}", escape(&alias))?;
        }
    }
    writeln!(out, "\nChoose a device with {BOLD}pctl init{BOLD:#}.")?;
    Ok(())
}
