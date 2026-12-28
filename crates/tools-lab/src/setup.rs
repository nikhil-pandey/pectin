//! Local setup. Only the card builder and OpenSSH prompt for secrets.
mod wizard;

use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{env, fs};

use pectin_tools_lab::{
    Result,
    inventory::{Device, Inventory, RecoveryKey},
    recovery::validate_pin,
};

use crate::output::{self, BOLD, DIM, GOOD, LABEL, WARNING, escape};

#[derive(clap::Args)]
#[command(after_help = "Choose 1 to connect a Pi or 3 to manage saved devices.
  pctl init bench       Resume setup for a saved Pi
  pctl init --key-only  Set up this controller's SSH key

Skip any connection you cannot set up yet. You can return later.
For scripts, supply a login and host or the recovery card details
  pctl hosts add bench --macos alex@pi.local
  pctl hosts add test --recovery 192.0.2.42 --known-hosts ./known_hosts")]
pub struct Init {
    /// Resume setup for a name from pctl hosts
    #[arg(value_name = "PI", conflicts_with = "key_only")]
    name: Option<String>,
    /// Create or reuse the controller's Ed25519 key and show its public key path
    #[arg(long)]
    key_only: bool,
}

#[derive(clap::Args)]
#[command(after_help = "Save local settings without connecting to the Pi.
  pctl hosts add bench --macos alex@pi.local
  pctl hosts add desk --macos pi-macos -F ./config
  pctl hosts add test --recovery 192.0.2.42 --known-hosts ./known_hosts
  pctl hosts add test --update --recovery 192.0.2.43

Use the current recovery address from UART and the trusted known_hosts
from this card's build. Keep that file on this computer. For macOS,
enable Remote Login and verify the host key before connecting.

With -F, choose the macOS key in that file. The --identity and
--generate-key options then require a recovery address.
Replacing a saved recovery fingerprint requires terminal confirmation.")]
pub struct Add {
    /// Short name to use in pctl commands
    name: String,
    /// macOS login and hostname or OpenSSH alias
    #[arg(long, value_name = "HOST")]
    macos: Option<String>,
    /// Use this OpenSSH configuration for macOS
    #[arg(short = 'F', value_name = "FILE")]
    config: Option<PathBuf>,
    /// Linux recovery address or alias without a username
    #[arg(long, value_name = "HOST")]
    recovery: Option<String>,
    /// Trusted known_hosts file from this recovery card's build
    #[arg(long, value_name = "FILE")]
    known_hosts: Option<PathBuf>,
    /// Existing SSH identity for recovery and for macOS without -F
    #[arg(long, value_name = "FILE")]
    identity: Option<PathBuf>,
    /// Use the controller's Ed25519 key, creating it if needed
    #[arg(long, conflicts_with = "identity")]
    generate_key: bool,
    /// Raspberry Pi Debug Probe serial number
    #[arg(long, value_name = "SERIAL")]
    probe: Option<String>,
    /// Change only the supplied settings on an existing Pi
    #[arg(long)]
    update: bool,
}

fn terminal() -> bool {
    io::stdin().is_terminal() && io::stderr().is_terminal()
}

fn prompt(label: &str) -> Result<String> {
    let mut out = output::stderr();
    write!(out, "{LABEL}{label}{LABEL:#}  ")?;
    out.flush()?;
    let mut line = String::new();
    if io::stdin().read_line(&mut line)? == 0 {
        return Err("setup cancelled".into());
    }
    Ok(line.trim().to_owned())
}

fn field<T>(label: &str, mut parse: impl FnMut(&str) -> Result<T>) -> Result<T> {
    loop {
        match parse(&prompt(label)?) {
            Ok(value) => return Ok(value),
            Err(error) => writeln!(
                output::stderr(),
                "{WARNING}{}{WARNING:#}",
                escape(&error.to_string())
            )?,
        }
    }
}

fn optional<T>(label: &str, parse: impl Fn(&str) -> Result<T>) -> Result<Option<T>> {
    field(label, |answer| {
        if answer.is_empty() {
            Ok(None)
        } else {
            parse(answer).map(Some)
        }
    })
}

/// One-based numbers match the choices shown in the terminal.
fn choice(title: &str, items: &[impl AsRef<str>], default: usize) -> Result<usize> {
    let mut out = output::stderr();
    writeln!(out, "\n{BOLD}{title}{BOLD:#}")?;
    for (i, item) in items.iter().enumerate() {
        writeln!(out, "  {LABEL}{:>2}{LABEL:#}  {}", i + 1, item.as_ref())?;
    }
    choice_number(items.len(), default)
}

fn choice_number(count: usize, default: usize) -> Result<usize> {
    field(&format!("Choose [{default}]"), |answer| {
        if answer.is_empty() {
            return Ok(default);
        }
        answer
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=count).contains(n))
            .ok_or_else(|| format!("Choose a number from 1 to {count}.").into())
    })
}

fn new_name(inventory: &Inventory) -> Result<String> {
    // A broken inventory cannot be fixed by entering another name.
    inventory.list()?;
    field("Name for this Pi (e.g. bench)", |name| {
        if inventory.get(name)?.is_some() {
            return Err(format!("{name} is already saved. Choose another name.").into());
        }
        Ok(name.to_owned())
    })
}

// Prompt input bypasses shell expansion. Accept ~/ paths without interpreting shell syntax.
fn local(path: PathBuf) -> Result<PathBuf> {
    if let Ok(suffix) = path.strip_prefix("~") {
        let home = env::var_os("HOME").ok_or("missing HOME")?;
        return Ok(PathBuf::from(home).join(suffix));
    }
    Ok(path)
}

fn existing_file(path: PathBuf) -> Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err("enter a file path".into());
    }
    let path = local(path)?;
    if !path.is_file() {
        return Err(format!("expected a file at {}", path.display()).into());
    }
    Ok(path.canonicalize()?)
}

fn quoted(path: &Path) -> String {
    format!(
        "'{}'",
        escape(&path.to_string_lossy()).replace('\'', "'\\''")
    )
}

fn controller_key(inventory: &Inventory) -> Result<PathBuf> {
    let key = inventory.ensure_key()?;
    let public = key.with_extension("pub");
    writeln!(
        output::stdout(),
        "{LABEL}Controller public key{LABEL:#}  {}
Share only the .pub file. If you set a passphrase, load the private key
  {BOLD}ssh-add {}{BOLD:#}",
        escape(&public.to_string_lossy()),
        quoted(&key)
    )?;
    Ok(key)
}

pub fn init(args: Init) -> Result<()> {
    if args.key_only {
        controller_key(&Inventory::open()?)?;
        return Ok(());
    }
    if !terminal() {
        return Err(
            "run pctl init in a terminal or use pctl hosts add bench --macos alex@pi.local".into(),
        );
    }
    wizard::run(args.name.as_deref())
}

pub fn edit(name: &str) -> Result<()> {
    if !terminal() {
        return Err("run pctl hosts edit in a terminal or use pctl hosts add NAME --update".into());
    }
    wizard::run(Some(name))
}

pub fn add(args: Add) -> Result<()> {
    let inventory = Inventory::open()?;
    let previous = inventory.get(&args.name)?;
    let mut device = match (&previous, args.update) {
        (Some(_), false) => {
            return Err(
                format!("{} is already saved. Use --update to change it", args.name).into(),
            );
        }
        (None, true) => {
            return Err(format!("unknown device {}. Omit --update to add it", args.name).into());
        }
        (Some(old), true) => old.clone(),
        (None, false) => Device {
            name: args.name,
            ..Device::default()
        },
    };
    device.macos = args.macos.or(device.macos);
    if let Some(file) = args.config {
        device.config = Some(existing_file(file)?);
    }
    device.recovery = args.recovery.or(device.recovery);
    device.probe = args.probe.or(device.probe);
    if device.is_empty() && args.known_hosts.is_none() {
        return Err(
            "choose a connection with pctl init or supply --macos, --known-hosts or --probe".into(),
        );
    }
    if device.config.is_some()
        && device.recovery.is_none()
        && device.known_hosts.is_none()
        && args.known_hosts.is_none()
        && (device.identity.is_some() || args.identity.is_some() || args.generate_key)
    {
        return Err("with -F, set IdentityFile in the macOS SSH config. A separate identity requires a recovery card".into());
    }
    if let Some(file) = args.known_hosts {
        enroll_card(&mut device, file)?;
    }
    if args.identity.is_some() || args.generate_key {
        device.recovery_key = RecoveryKey::Shared;
    }
    if let Some(file) = args.identity {
        device.identity = Some(existing_file(file)?);
    }
    save(&inventory, device, previous.as_ref(), args.generate_key)
}

fn save(
    inventory: &Inventory,
    mut device: Device,
    previous: Option<&Device>,
    generate_key: bool,
) -> Result<()> {
    if generate_key {
        device.identity = Some(inventory.key_path());
    }
    device.validate()?;
    if generate_key {
        controller_key(inventory)?;
        if device.known_hosts.is_some() {
            writeln!(
                output::stdout(),
                "Recovery must have been prepared with this public key."
            )?;
        }
    }
    if let Some(old) = previous {
        inventory.replace(old, &device)?;
    } else {
        inventory.add(&device)?;
    }
    saved(&device)
}

fn enroll_card(device: &mut Device, path: PathBuf) -> Result<()> {
    let file = existing_file(path)?;
    let fingerprint = validate_pin(&file)?;
    if let Some(old) = &device.recovery_fingerprint
        && old != &fingerprint
    {
        writeln!(
            output::stderr(),
            "{WARNING}The recovery host key for {} has changed{WARNING:#}
  Saved  {old}
  New    {fingerprint}
Verify the new fingerprint against the card's preparation output.",
            device.name
        )?;
        if !terminal() {
            return Err(
                "kept the saved fingerprint. Run this command in a terminal to confirm replacement"
                    .into(),
            );
        }
        if prompt("Type REPLACE to trust the new key (Enter to cancel)")? != "REPLACE" {
            return Err("kept the saved recovery fingerprint".into());
        }
    }
    device.known_hosts = Some(file);
    device.recovery_fingerprint = Some(fingerprint);
    Ok(())
}

fn saved(device: &Device) -> Result<()> {
    let name = &device.name;
    let mut out = output::stdout();
    writeln!(
        out,
        "{GOOD}Saved {name}{GOOD:#}  {DIM}Connection unchecked{DIM:#}"
    )?;
    if let Some(fingerprint) = &device.recovery_fingerprint {
        writeln!(out, "{LABEL}Recovery host key{LABEL:#}  {fingerprint}")?;
    }
    if let Some(host) = &device.macos {
        macos_instructions(device, host)?;
    }
    if device.known_hosts.is_some() && device.recovery.is_none() {
        writeln!(
            out,
            "When recovery boots, run {BOLD}pctl init {name}{BOLD:#} to choose its address."
        )?;
    }
    if device.macos.is_some() || device.recovery.is_some() {
        writeln!(out, "Check the Pi with {BOLD}pctl status {name}{BOLD:#}")?;
    } else if device.probe.is_some() {
        writeln!(out, "Check the probe with {BOLD}pctl uart list{BOLD:#}")?;
    }
    Ok(())
}

fn macos_instructions(device: &Device, host: &str) -> Result<()> {
    let mut out = output::stdout();
    writeln!(
        out,
        "\n{BOLD}First sign-in{BOLD:#}  {DIM}Skip if SSH already works.{DIM:#}\nEnable Remote Login on the Pi. Authorize your public key for this account."
    )?;
    let options = match (&device.config, &device.identity) {
        (Some(file), _) => format!(" -F {}", quoted(file)),
        (None, Some(file)) => {
            let mut public = file.clone();
            public.add_extension("pub");
            if public.is_file() {
                writeln!(out, "Public key  {}", escape(&public.to_string_lossy()))?;
            }
            format!(" -i {}", quoted(file))
        }
        (None, None) => String::new(),
    };
    writeln!(
        out,
        "Check the host fingerprint on the Pi before accepting it, then exit SSH.\n  {LABEL}ssh{options} {host}{LABEL:#}\n"
    )?;
    Ok(())
}

fn staging_key(inventory: &Inventory) -> Result<(Option<PathBuf>, PathBuf)> {
    let (identity, public) = match choice(
        "Which key will the controller use?",
        &[
            "This Mac's pctl key · create or reuse",
            "An existing SSH key on this Mac",
            "Another controller's public key · .pub file only",
        ],
        1,
    )? {
        2 => field("Private key file", |value| {
            let path = existing_file(value.into())?;
            let mut public = path.clone();
            public.add_extension("pub");
            Ok((Some(path), existing_file(public)?))
        })?,
        3 => (
            None,
            field("Controller public key (.pub)", |value| {
                existing_file(value.into())
            })?,
        ),
        _ => {
            let key = controller_key(inventory)?;
            let public = key.with_extension("pub");
            (Some(key), public)
        }
    };
    let contents = fs::read_to_string(&public)?;
    let line = contents.trim();
    if !line.starts_with("ssh-ed25519 ") || line.contains(['\r', '\n']) {
        return Err("supply one Ed25519 public key in the .pub file".into());
    }
    if let Some(key) = &identity {
        // -l can consult the adjacent .pub file. Derive the public key from
        // the private file itself and ignore any trailing key comments.
        let derived = Command::new("/usr/bin/ssh-keygen")
            .args(["-y", "-f"])
            .arg(key)
            .env("SSH_ASKPASS_REQUIRE", "never")
            .stdin(Stdio::inherit())
            .stderr(Stdio::inherit())
            .output()?;
        if !derived.status.success() {
            return Err("ssh-keygen could not open the selected private key".into());
        }
        let derived = String::from_utf8_lossy(&derived.stdout);
        if !derived
            .split_ascii_whitespace()
            .take(2)
            .eq(line.split_ascii_whitespace().take(2))
        {
            return Err("the .pub file does not match the selected private key".into());
        }
    } else if !Command::new("/usr/bin/ssh-keygen")
        .args(["-l", "-f"])
        .arg(&public)
        .output()?
        .status
        .success()
    {
        return Err("ssh-keygen could not read the controller's Ed25519 public key".into());
    }
    Ok((identity, public))
}

pub fn prepare() -> Result<()> {
    const BUILDER: &str = "crates/tools-lab/prepare.py";
    if !cfg!(target_os = "macos") {
        return Err("prepare recovery files on a Mac. See crates/tools-lab/README.md".into());
    }
    if !terminal() || !Path::new(BUILDER).is_file() {
        return Err("run pctl prepare in a terminal from the Pectin checkout root".into());
    }
    let missing: Vec<_> = ["python3", "tar", "clang", "ld.lld", "ssh-keygen"]
        .into_iter()
        .filter(|tool| !crate::devices::installed(tool))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "add {} to PATH before preparing a card. See crates/tools-lab/README.md",
            missing.join(", ")
        )
        .into());
    }
    writeln!(
        output::stderr(),
        "\n{BOLD}Pi 5 · Linux recovery{BOLD:#}
This stages private files on your Mac. The SD card stays unchanged.
Use a verified BOOT backup from a working Pectin SD card.\n"
    )?;
    let inventory = Inventory::open()?;
    let mut devices = inventory.list()?;
    let previous = if devices.is_empty() {
        None
    } else {
        let mut items = vec!["A new Pi".to_owned()];
        items.extend(
            devices
                .iter()
                .map(|device| format!("{} · keep existing macOS and probe settings", device.name)),
        );
        match choice("Which Pi is this card for?", &items, 1)? {
            1 => None,
            number => Some(devices.remove(number - 2)),
        }
    };
    let mut device = match &previous {
        Some(pi) => pi.clone(),
        None => Device {
            name: new_name(&inventory)?,
            ..Device::default()
        },
    };
    let archive = field(
        "Alpine archive (alpine-rpi-3.25.1-aarch64.tar.gz)",
        |path| existing_file(path.into()),
    )?;
    let original = field("BOOT backup directory", |path| {
        let original = local(path.into())?;
        if path.is_empty() || !original.join("config.txt").is_file() {
            return Err("choose the BOOT backup directory containing config.txt".into());
        }
        Ok(original)
    })?;
    let stage = field("New private output directory", |path| {
        let stage = std::path::absolute(local(path.into())?)?;
        if stage.try_exists()? {
            return Err("choose a new output directory. The builder creates it for you".into());
        }
        Ok(stage)
    })?;
    writeln!(
        output::stderr(),
        "\nRecovery Wi-Fi is separate from macOS. The card and image will contain
a reusable WPA2 key if you enable Wi-Fi. Keep both private.
The builder will ask privately for the network name and passphrase."
    )?;
    let country = if choice(
        "Recovery network",
        &["Ethernet only", "Wi-Fi and Ethernet"],
        1,
    )? == 2
    {
        Some(field("Wi-Fi country code (e.g. US)", |code| {
            if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_alphabetic()) {
                return Err("use the two-letter country code for the Pi's location".into());
            }
            Ok(code.to_ascii_uppercase())
        })?)
    } else {
        None
    };
    if country.is_some() && !crate::devices::installed("7zz") {
        return Err(
            "add 7zz from 7-Zip to PATH for recovery Wi-Fi, then run pctl prepare again".into(),
        );
    }
    let (identity, public) = staging_key(&inventory)?;

    // prepare.py reads both network credentials privately from the terminal.
    let mut builder = Command::new("python3");
    builder.arg(BUILDER);
    if let Some(country) = country {
        builder.arg("--wifi-country").arg(country);
    }
    let status = builder
        .arg("--")
        .arg(archive)
        .arg(original)
        .arg(public)
        .arg(&stage)
        .status()
        .map_err(|error| format!("cannot start python3 for {BUILDER}: {error}"))?;
    if !status.success() {
        return Err(
            format!("card preparation failed with {status}. Leave the SD card unchanged").into(),
        );
    }
    let external = identity.is_none();
    device.recovery_key = identity
        .map(RecoveryKey::File)
        .unwrap_or(RecoveryKey::OpenSsh);
    device.recovery = None;
    let pin = stage.join("known_hosts");
    enroll_card(&mut device, pin.clone())?;
    if let Some(old) = previous {
        inventory.replace(&old, &device)?;
    } else {
        inventory.add(&device)?;
    }
    writeln!(
        output::stdout(),
        "\n{GOOD}Recovery files staged{GOOD:#}  {}
Keep the matching key file at {}.
Follow “Install once” in crates/tools-lab/README.md.
Run pctl logs -f before booting to see the recovery address.",
        escape(&stage.to_string_lossy()),
        escape(&pin.to_string_lossy())
    )?;
    if let (true, Some(fingerprint)) = (external, &device.recovery_fingerprint) {
        writeln!(
            output::stdout(),
            "{LABEL}Recovery host key{LABEL:#}  {fingerprint}
Transfer known_hosts over a trusted channel to the controller.
Keep the private key on that controller. Compare the fingerprint shown
there with the one above. Replace the address and file paths as needed.
  pctl hosts add {} --recovery 192.0.2.42 --known-hosts ./known_hosts \\
    --identity ~/.ssh/id_ed25519
If you used pctl init --key-only there, use --generate-key in place of
--identity and its path. Then run pctl status {} on the controller.",
            device.name,
            device.name
        )?;
        return Ok(());
    }
    writeln!(
        output::stdout(),
        "After recovery boots, run {BOLD}pctl init {}{BOLD:#} to choose its address.",
        device.name
    )?;
    Ok(())
}
