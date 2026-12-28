//! Interactive choices for one device. Keep the saved entry intact until Finish.
use std::io::Write;
use std::path::PathBuf;

use pectin_tools_lab::{
    Result, bonjour, hosts,
    inventory::{Device, Inventory, RecoveryKey},
    logs, uart, validate_monitor_host, validate_recovery_host,
};

use super::{choice, controller_key, enroll_card, existing_file, new_name, optional, prepare};
use crate::{
    devices,
    output::{self, BOLD, DIM, GOOD, LABEL, WARNING, escape},
    status,
};

pub fn run(name: Option<&str>) -> Result<()> {
    let inventory = Inventory::open()?;
    if let Some(name) = name {
        return configure(&inventory, Some(devices::saved(Some(name))?));
    }
    let saved = inventory.list()?;
    let mut out = output::stderr();
    writeln!(out, "{BOLD}Welcome to Pectin{BOLD:#}")?;
    match uart::ports() {
        Ok(ports) if ports.len() == 1 => {
            writeln!(out, "{GOOD}●{GOOD:#} Raspberry Pi Debug Probe connected")?
        }
        Ok(ports) if ports.is_empty() => {
            writeln!(out, "{DIM}No Debug Probe attached · optional{DIM:#}")?
        }
        Ok(ports) => writeln!(
            out,
            "{GOOD}●{GOOD:#} {} Debug Probes connected",
            ports.len()
        )?,
        Err(error) => writeln!(
            out,
            "{WARNING}Probe check unavailable{WARNING:#}  {}",
            escape(&error.to_string())
        )?,
    }
    let card = if cfg!(target_os = "macos") {
        "Prepare a new recovery card"
    } else {
        "Prepare a recovery card · Mac instructions"
    };
    let manage = format!("Manage saved devices ({})", saved.len());
    let actions = [
        "Connect an existing Pi",
        card,
        &manage,
        "Set up controller SSH key",
    ];
    loop {
        match choice("What would you like to do?", &actions, 1)? {
            1 => return configure(&inventory, None),
            2 if cfg!(target_os = "macos") => return prepare(),
            2 => writeln!(
                out,
                "\nRun pctl prepare on a Mac from the Pectin checkout.\nUse option 4 here first and take only the .pub file to the Mac."
            )?,
            3 if saved.is_empty() => writeln!(
                out,
                "\nNo devices saved yet. Choose 1 to connect your first Pi."
            )?,
            3 => {
                let devices: Vec<_> = saved
                    .iter()
                    .map(|pi| format!("{}  ·  {}", pi.name, devices::endpoints(pi)))
                    .collect();
                if let Some(index) = select("Which Pi would you like to manage?", &devices)? {
                    return configure(&inventory, Some(saved[index].clone()));
                }
            }
            _ => return controller_key(&inventory).map(|_| ()),
        }
    }
}

// Compare each connection with the last save. Neither a configured address
// nor a paired USB serial tells us whether the device is currently reachable.
fn connections(device: &Device, saved: Option<&Device>, default: usize) -> Result<usize> {
    let mut out = output::stderr();
    let changed = saved != Some(device);
    let empty = Device::default();
    let old = saved.unwrap_or(&empty);
    let compact =
        terminal_size::terminal_size_of(std::io::stderr()).is_some_and(|(width, _)| width.0 < 56);
    write!(out, "\n{BOLD}{} · Connection settings{BOLD:#}", device.name)?;
    if changed {
        let gap = if compact { "\n" } else { "  " };
        writeln!(out, "{gap}{WARNING}Unsaved changes{WARNING:#}")?;
    } else {
        writeln!(out)?;
    }
    let macos_changed =
        device.macos != old.macos || device.config != old.config || device.identity != old.identity;
    let recovery_changed = device.recovery != old.recovery
        || device.known_hosts != old.known_hosts
        || device.recovery_fingerprint != old.recovery_fingerprint
        || (device.known_hosts.is_some() && device.recovery_identity() != old.recovery_identity());
    let probe = match (&device.probe, &old.probe) {
        (Some(serial), Some(old)) if serial == old => Some("Paired by USB serial"),
        (Some(_), _) => Some("Pair by USB serial"),
        (None, Some(_)) => Some("Remove pairing"),
        _ => None,
    };
    let rows = [
        ("macOS", macos_changed, device.macos.as_deref(), false),
        (
            "Linux recovery",
            recovery_changed,
            device.recovery.as_deref(),
            device.known_hosts.is_some() && device.recovery.is_none(),
        ),
        ("Debug Probe", device.probe != old.probe, probe, false),
    ];
    for (index, (name, edited, detail, partial)) in rows.into_iter().enumerate() {
        let (style, state) = if edited {
            (WARNING, "* Unsaved")
        } else if partial {
            (WARNING, "◐ Partial")
        } else if detail.is_none() {
            (anstyle::Style::new(), "– Not set")
        } else {
            (GOOD, "✓ Saved")
        };
        let detail = detail.unwrap_or(if partial {
            "Needs an address"
        } else {
            "Optional"
        });
        let gap = if compact { "\n       " } else { "  " };
        writeln!(
            out,
            "  {LABEL}{:>2}{LABEL:#}  {name:<15}  {style}{state:<9}{style:#}{gap}{detail}",
            index + 1
        )?;
    }
    writeln!(out, "\n{BOLD}Actions{BOLD:#}")?;
    let mut actions = vec![if changed { "Save and finish" } else { "Finish" }];
    if device.macos.is_some() || device.recovery.is_some() {
        actions.push(if changed {
            "Save and check status over SSH"
        } else {
            "Check status over SSH"
        });
    }
    if changed {
        actions.push("Discard changes");
    }
    for (index, label) in actions.iter().enumerate() {
        let number = index + 4;
        let style = if number == default {
            BOLD
        } else {
            anstyle::Style::new()
        };
        writeln!(
            out,
            "  {LABEL}{number:>2}{LABEL:#}  {style}{label}{style:#}"
        )?;
    }
    super::choice_number(3 + actions.len(), default)
}

fn configure(inventory: &Inventory, previous: Option<Device>) -> Result<()> {
    let mut device = match &previous {
        Some(saved) => saved.clone(),
        None => Device {
            name: new_name(inventory)?,
            ..Device::default()
        },
    };
    let mut default = if device.is_empty() { 1 } else { 4 };
    writeln!(
        output::stderr(),
        "\nChoose 1–3 to edit a connection or 4 to finish. SSH checks are optional."
    )?;
    loop {
        let changed = previous.as_ref() != Some(&device);
        let can_check = device.macos.is_some() || device.recovery.is_some();
        let action = connections(&device, previous.as_ref(), default)?;
        let mut next = device.clone();
        match action {
            1 => macos(inventory, &mut next)?,
            2 => recovery_card(inventory, &mut next)?,
            3 => probe_choice(&mut next)?,
            4 | 5 if action == 4 || can_check => {
                if changed {
                    match &previous {
                        Some(old) => inventory.replace(old, &device)?,
                        None => inventory.add(&device)?,
                    }
                    writeln!(output::stdout(), "\n{GOOD}Saved {}{GOOD:#}", device.name)?;
                    if let Some(host) = &device.macos
                        && previous.as_ref().is_none_or(|old| {
                            old.macos != device.macos || old.identity != device.identity
                        })
                    {
                        super::macos_instructions(&device, host)?;
                    }
                }
                writeln!(
                    output::stdout(),
                    "Resume with {BOLD}pctl init {}{BOLD:#}",
                    device.name
                )?;
                if action == 5 {
                    return status::run(inventory, &device);
                }
                if can_check {
                    writeln!(
                        output::stdout(),
                        "Check the Pi with {BOLD}pctl status {}{BOLD:#}",
                        device.name
                    )?;
                }
                if device.probe.is_some() {
                    writeln!(
                        output::stdout(),
                        "Record UART with {BOLD}pctl uart capture {}{BOLD:#}",
                        device.name
                    )?;
                }
                return Ok(());
            }
            _ => {
                writeln!(output::stdout(), "No device settings changed.")?;
                return Ok(());
            }
        }
        next.validate()?;
        if next != device {
            default = 4;
            device = next;
        }
    }
}

fn select(title: &str, values: &[String]) -> Result<Option<usize>> {
    let mut items = values.to_vec();
    items.push("Back".into());
    let index = choice(title, &items, items.len())? - 1;
    Ok((index < values.len()).then_some(index))
}

fn macos(inventory: &Inventory, device: &mut Device) -> Result<()> {
    let mut out = output::stderr();
    if let Some(host) = &device.macos {
        writeln!(out, "\n{BOLD}Current macOS connection{BOLD:#}  {host}")?;
        if device.config.is_some() {
            writeln!(out, "Your saved SSH settings will be reused.")?;
        }
        if choice(
            "macOS connection",
            &[
                "Keep this connection and go back",
                "Choose a different connection",
            ],
            1,
        )? == 1
        {
            return Ok(());
        }
    }
    let method = choice(
        "How do you reach this Pi?",
        &[
            "Find it on this network with Bonjour",
            "Choose a saved OpenSSH alias",
            "Enter its hostname or IP address",
            "Back",
        ],
        1,
    )?;
    let target = match method {
        1 => {
            writeln!(out, "Looking for computers advertising Remote Login…")?;
            let hosts = match bonjour::ssh_hosts() {
                Ok(hosts) => hosts,
                Err(e) => {
                    writeln!(
                        out,
                        "{} · You can enter an address instead.",
                        escape(&e.to_string())
                    )?;
                    return Ok(());
                }
            };
            if hosts.is_empty() {
                writeln!(
                    out,
                    "No SSH hosts found. Check Wi-Fi and Remote Login or enter an address."
                )?;
                return Ok(());
            }
            let Some(index) = select("Which host is your Pi? Other computers may appear.", &hosts)?
            else {
                return Ok(());
            };
            hosts[index].clone()
        }
        2 => {
            let names = match hosts::aliases(device.config.as_deref()) {
                Ok(names) => names,
                Err(e) => {
                    writeln!(out, "Cannot read aliases · {}", escape(&e.to_string()))?;
                    return Ok(());
                }
            };
            if names.is_empty() {
                writeln!(
                    out,
                    "No SSH aliases saved. Choose Bonjour or enter an address."
                )?;
                return Ok(());
            }
            let Some(index) = select("Which SSH alias connects to macOS?", &names)? else {
                return Ok(());
            };
            names[index].clone()
        }
        3 => {
            let Some(host) = optional(
                "Pi hostname or IP (e.g. pi.local, Enter to go back)",
                |host| {
                    validate_recovery_host(host).map_err(
                        |_| "enter the hostname only. The next step asks for the username",
                    )?;
                    Ok(host.to_owned())
                },
            )?
            else {
                return Ok(());
            };
            host
        }
        _ => return Ok(()),
    };
    let login = if method == 2 {
        target
    } else {
        let Some(login) = optional("macOS username on the Pi (Enter to go back)", |user| {
            let login = format!("{user}@{target}");
            validate_monitor_host(&login)?;
            Ok(login)
        })?
        else {
            return Ok(());
        };
        login
    };
    if device.config.is_none() {
        // Keep the existing card identity independent when changing the macOS key.
        let previous_key = device.recovery_identity().map(PathBuf::from);
        if method == 2 {
            device.identity = None;
        } else if !choose_key(inventory, device, false)? {
            return Ok(());
        }
        if device.known_hosts.is_some() && device.recovery_key == RecoveryKey::Shared {
            device.recovery_key = previous_key
                .map(RecoveryKey::File)
                .unwrap_or(RecoveryKey::OpenSsh);
        }
    }
    device.macos = Some(login);
    Ok(())
}

fn choose_key(inventory: &Inventory, device: &mut Device, recovery: bool) -> Result<bool> {
    let managed = if inventory.key_path().is_file() {
        "Use this controller’s pctl key"
    } else {
        "Create a pctl key for this controller"
    };
    let mut choices = vec!["Use my usual SSH settings", "Choose a key file", "Back"];
    let has_managed = !recovery || inventory.key_path().is_file();
    if has_managed {
        choices.insert(0, managed);
    }
    let title = if recovery {
        "Which key was used to prepare this card?"
    } else {
        "SSH key for macOS"
    };
    let selected = choice(title, &choices, if recovery { choices.len() } else { 1 })?;
    let key = match selected - usize::from(has_managed) {
        0 => Some(controller_key(inventory)?),
        1 => None,
        2 => {
            let Some(path) = optional("Private key file (Enter to go back)", |value| {
                existing_file(value.into())
            })?
            else {
                return Ok(false);
            };
            Some(path)
        }
        _ => return Ok(false),
    };
    if recovery {
        device.recovery_key = key.map(RecoveryKey::File).unwrap_or(RecoveryKey::OpenSsh);
    } else {
        device.identity = key;
    }
    Ok(true)
}

fn recovery_card(inventory: &Inventory, device: &mut Device) -> Result<()> {
    let mut out = output::stderr();
    let mut replace = device.known_hosts.is_none();
    if !replace {
        match choice(
            "Linux recovery",
            &[
                "Choose the current address",
                "Use a different recovery card",
                "Back",
            ],
            1,
        )? {
            1 => (),
            2 => replace = true,
            _ => return Ok(()),
        }
    }
    if replace {
        writeln!(
            out,
            "\nRecovery tests kernels from the SD card. It has its own SSH host key.\nUse the known_hosts file from this card’s preparation. If you don’t have\nit yet, skip this step and return when the card is ready."
        )?;
        let hint = std::env::var_os("PCTL_KNOWN_HOSTS")
            .map(PathBuf::from)
            .filter(|p| p.is_file());
        let mut choices = vec![
            if device.known_hosts.is_some() {
                "Keep the current card and go back"
            } else {
                "Set up later and go back"
            }
            .to_owned(),
            "Choose the card’s known_hosts file".into(),
        ];
        if let Some(file) = &hint {
            choices.push(format!("Use {}", escape(&file.to_string_lossy())));
        }
        let file = match choice("Recovery card", &choices, 1)? {
            2 => {
                let Some(path) = optional("Card file (Enter to go back)", |file| {
                    existing_file(file.into())
                })?
                else {
                    return Ok(());
                };
                path
            }
            3 => hint.unwrap(),
            _ => {
                if device.known_hosts.is_none() {
                    writeln!(out, "Skipped Linux recovery. You can finish without it.")?;
                }
                return Ok(());
            }
        };
        let mut card = device.clone();
        if let Err(e) = enroll_card(&mut card, file) {
            writeln!(out, "{WARNING}{}{WARNING:#}", escape(&e.to_string()))?;
            return Ok(());
        }
        if device.recovery_fingerprint.is_none() {
            writeln!(
                out,
                "Compare this fingerprint with the one from card preparation.\n  {}",
                card.recovery_fingerprint.as_ref().unwrap()
            )?;
            if choice(
                "Does the fingerprint match?",
                &["Skip for now", "Yes, trust this card"],
                1,
            )? != 2
            {
                return Ok(());
            }
        }
        if device.recovery_fingerprint != card.recovery_fingerprint {
            card.recovery = None;
        }
        if !choose_key(inventory, &mut card, true)? {
            return Ok(());
        }
        *device = card;
    }
    let leases = match logs::recovery_addresses() {
        Ok(leases) => leases,
        Err(e) => {
            writeln!(
                out,
                "Cannot read the UART recording · {}",
                escape(&e.to_string())
            )?;
            Vec::new()
        }
    };
    let mut choices = vec![if device.recovery.is_some() {
        "Keep the saved address".to_string()
    } else {
        "Set the address later".to_string()
    }];
    for (ip, interface) in &leases {
        choices.push(format!("{ip} · {interface} · recorded on UART"));
    }
    choices.push("Enter a recovery address".into());
    if leases.is_empty() {
        writeln!(
            out,
            "No recovery address recorded for the latest boot.\nRun pctl logs -f before recovery boots, then resume with pctl init {}.",
            device.name
        )?;
    } else {
        writeln!(
            out,
            "Check that the recorded address belongs to this Pi’s current boot."
        )?;
    }
    let selected = choice("Recovery address", &choices, 1)?;
    if selected == choices.len() {
        if let Some(host) = optional("Address (e.g. 192.0.2.42, Enter to skip)", |value| {
            validate_recovery_host(value)?;
            Ok(value.to_owned())
        })? {
            device.recovery = Some(host);
        }
    } else if selected > 1 {
        device.recovery = Some(leases[selected - 2].0.to_string());
    }
    Ok(())
}

fn probe_choice(device: &mut Device) -> Result<()> {
    let ports = match uart::ports() {
        Ok(ports) => ports,
        Err(e) => {
            writeln!(
                output::stderr(),
                "Cannot list probes · {}",
                escape(&e.to_string())
            )?;
            return Ok(());
        }
    };
    let mut choices = Vec::new();
    let mut serials = Vec::new();
    for port in &ports {
        if let Some(serial) = &port.serial
            && ports
                .iter()
                .filter(|p| p.serial.as_ref() == Some(serial))
                .count()
                == 1
        {
            choices.push(format!("{} · {}", escape(&port.path), escape(serial)));
            serials.push(serial.clone());
        }
    }
    if choices.is_empty() {
        writeln!(
            output::stderr(),
            "No probe with a unique serial found. Check the USB connection and run pctl uart list."
        )?;
    }
    if device.probe.is_some() {
        choices.push("Remove the saved pairing".into());
    }
    if let Some(index) = select("Which Debug Probe is connected to this Pi?", &choices)? {
        device.probe = serials.get(index).cloned();
    }
    Ok(())
}
