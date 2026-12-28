//! Private controller settings, SSH identity and last successful observations.
use std::collections::BTreeMap;
use std::env;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::net::IpAddr;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::process::{self, Command};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{Result, validate_monitor_host, validate_recovery_host};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub name: String,
    pub macos: Option<String>,
    pub config: Option<PathBuf>,
    pub recovery: Option<String>,
    pub known_hosts: Option<PathBuf>,
    pub recovery_fingerprint: Option<String>,
    pub identity: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "RecoveryKey::is_shared")]
    pub recovery_key: RecoveryKey,
    pub probe: Option<String>,
}

/// Entries created with --identity use one key unless the user picks another for recovery.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryKey {
    #[default]
    Shared,
    OpenSsh,
    File(PathBuf),
}

impl RecoveryKey {
    fn is_shared(&self) -> bool {
        matches!(self, Self::Shared)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub environment: String,
    pub model: Option<String>,
    pub os_version: Option<String>,
    pub time_ms: u64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Devices {
    devices: Vec<Device>,
}

type Observations = BTreeMap<String, Observation>;

pub struct Inventory {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub state_dir: PathBuf,
}

fn validate_name(name: &str) -> Result<()> {
    if name.parse::<IpAddr>().is_ok() {
        return Err("choose a device name distinct from an IP address".into());
    }
    if !name.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(
            "device names start with a letter or digit and use only A-Z, a-z, 0-9, '.', '_' or '-'"
                .into(),
        );
    }
    Ok(())
}

impl Device {
    pub fn recovery_identity(&self) -> Option<&Path> {
        match &self.recovery_key {
            RecoveryKey::Shared => self.identity.as_deref(),
            RecoveryKey::OpenSsh => None,
            RecoveryKey::File(file) => Some(file),
        }
    }

    /// A named Pi can be saved before its first boot or before a probe is attached.
    pub fn is_empty(&self) -> bool {
        self.macos.is_none()
            && self.recovery.is_none()
            && self.known_hosts.is_none()
            && self.probe.is_none()
    }

    /// Validate stored settings without opening SSH files or contacting the device.
    pub fn validate(&self) -> Result<()> {
        validate_name(&self.name)?;
        if let Some(host) = &self.macos {
            validate_monitor_host(host)?;
        } else if self.config.is_some() {
            return Err("an SSH configuration requires a macOS host".into());
        }
        if let Some(host) = &self.recovery {
            validate_recovery_host(host)?;
            if self.known_hosts.is_none() {
                return Err("a recovery address requires the card's known_hosts file".into());
            }
        }
        if self.known_hosts.is_some() != self.recovery_fingerprint.is_some() {
            return Err(
                "the card's known_hosts file and recovery fingerprint must be saved together"
                    .into(),
            );
        }
        if let Some(fingerprint) = &self.recovery_fingerprint {
            // OpenSSH displays the 32-byte digest as unpadded base64.
            let digest = fingerprint.strip_prefix("SHA256:").unwrap_or_default();
            if digest.len() != 43
                || !digest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+/".contains(&b))
            {
                return Err("expected an OpenSSH SHA256 fingerprint for the recovery key".into());
            }
        }
        if let Some(serial) = &self.probe
            && (serial.is_empty() || !serial.bytes().all(|b| b.is_ascii_graphic() && b != b'/'))
        {
            return Err("expected a Debug Probe serial number".into());
        }
        for path in [
            self.config.as_deref(),
            self.known_hosts.as_deref(),
            self.identity.as_deref(),
            self.recovery_identity(),
        ]
        .into_iter()
        .flatten()
        {
            // OpenSSH expands tokens and environment variables in identity and pin paths.
            let text = path.to_str().ok_or("SSH file paths must be UTF-8")?;
            if !path.is_absolute()
                || path.file_name().is_none()
                || path.components().any(|c| c == Component::ParentDir)
                || text.contains(char::is_control)
                || text.contains(['"', '\\', '%', '$'])
            {
                return Err("use absolute, literal SSH file paths without '..' components".into());
            }
        }
        Ok(())
    }
}

impl Observation {
    fn validate(&self) -> Result<()> {
        if !matches!(self.environment.as_str(), "macOS" | "Recovery") {
            return Err("expected macOS or Recovery for the observed environment".into());
        }
        for value in [&self.model, &self.os_version].into_iter().flatten() {
            if value.trim().is_empty() || value.contains(char::is_control) {
                return Err("invalid device model or OS version".into());
            }
        }
        Ok(())
    }
}

fn directory(variable: &str, linux: &str, macos: &str) -> Result<PathBuf> {
    if let Some(base) = env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return Ok(base.join("pectin"));
    }
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or("expected an absolute HOME directory")?;
    Ok(home.join(if cfg!(target_os = "macos") {
        macos
    } else {
        linux
    }))
}

impl Inventory {
    /// Resolve locations only. Listing an empty inventory creates no files.
    pub fn open() -> Result<Self> {
        let support = "Library/Application Support/Pectin";
        Ok(Self {
            config_dir: directory("XDG_CONFIG_HOME", ".config/pectin", support)?,
            data_dir: directory("XDG_DATA_HOME", ".local/share/pectin", support)?,
            state_dir: directory(
                "XDG_STATE_HOME",
                ".local/state/pectin",
                "Library/Logs/Pectin",
            )?,
        })
    }

    pub fn list(&self) -> Result<Vec<Device>> {
        let Devices { mut devices } = read(&self.config_dir, "devices.toml")?;
        for device in &devices {
            device.validate()?;
        }
        devices.sort_by_cached_key(|device| device.name.to_ascii_lowercase());
        if devices
            .windows(2)
            .any(|pair| pair[0].name.eq_ignore_ascii_case(&pair[1].name))
        {
            return Err("duplicate device name in devices.toml".into());
        }
        Ok(devices)
    }

    pub fn get(&self, name: &str) -> Result<Option<Device>> {
        validate_name(name)?;
        Ok(self
            .list()?
            .into_iter()
            .find(|device| device.name.eq_ignore_ascii_case(name)))
    }

    pub fn add(&self, device: &Device) -> Result<()> {
        device.validate()?;
        let _lock = lock(&self.config_dir)?;
        let mut devices = self.list()?;
        if devices
            .iter()
            .any(|existing| existing.name.eq_ignore_ascii_case(&device.name))
        {
            return Err(format!("device {} already exists", device.name).into());
        }
        devices.push(device.clone());
        self.save_devices(&device.name, devices)
    }

    /// Reject an update if a second client edited the device during setup.
    pub fn replace(&self, previous: &Device, next: &Device) -> Result<()> {
        next.validate()?;
        if !previous.name.eq_ignore_ascii_case(&next.name) {
            return Err("cannot change a device's name during setup".into());
        }
        self.update(&next.name, Some((previous, next)))
    }

    pub fn remove(&self, name: &str) -> Result<()> {
        validate_name(name)?;
        self.update(name, None)
    }

    fn update(&self, name: &str, replacement: Option<(&Device, &Device)>) -> Result<()> {
        let _lock = lock(&self.config_dir)?;
        let mut devices = self.list()?;
        let index = devices
            .iter()
            .position(|device| device.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("unknown device {name}"))?;
        if let Some((previous, next)) = replacement {
            if &devices[index] != previous {
                return Err(
                    format!("device {name} changed during setup. Review it and retry").into(),
                );
            }
            if previous == next {
                return Ok(());
            }
            devices[index] = next.clone();
        } else {
            devices.remove(index);
        }
        self.save_devices(name, devices)
    }

    fn save_devices(&self, name: &str, devices: Vec<Device>) -> Result<()> {
        // Drop old state first so a replacement never inherits the previous board's details.
        let mut observations = self.observations()?;
        if observations.remove(&name.to_ascii_lowercase()).is_some() {
            write(&self.state_dir, "last_seen.toml", &observations)?;
        }
        write(&self.config_dir, "devices.toml", &Devices { devices })
    }

    fn observations(&self) -> Result<Observations> {
        let observations: Observations = read(&self.state_dir, "last_seen.toml")?;
        for (name, observation) in &observations {
            validate_name(name)?;
            observation.validate()?;
        }
        Ok(observations)
    }

    pub fn observe(&self, device: &Device, observation: &Observation) -> Result<()> {
        observation.validate()?;
        let _lock = lock(&self.config_dir)?;
        let name = &device.name;
        if self.get(name)?.as_ref() != Some(device) {
            return Err(format!("device {name} changed while checking its status").into());
        }
        let mut observations = self.observations()?;
        let key = name.to_ascii_lowercase();
        let mut latest = observation.clone();
        if let Some(previous) = observations.get(&key) {
            if previous.time_ms > latest.time_ms {
                return Ok(());
            }
            // Recovery reports its boot selection without identifying the board.
            if latest.environment == "Recovery" && latest.model.is_none() {
                latest.model.clone_from(&previous.model);
            }
        }
        observations.insert(key, latest);
        write(&self.state_dir, "last_seen.toml", &observations)
    }

    pub fn last_seen(&self, name: &str) -> Result<Option<Observation>> {
        validate_name(name)?;
        Ok(self.observations()?.remove(&name.to_ascii_lowercase()))
    }

    pub fn key_path(&self) -> PathBuf {
        self.data_dir.join("ssh/id_ed25519")
    }

    /// Let OpenSSH prompt directly. The controller never reads the passphrase.
    pub fn ensure_key(&self) -> Result<PathBuf> {
        let _lock = lock(&self.data_dir)?;
        let key = self.key_path();
        let directory = self.data_dir.join("ssh");
        if directory.try_exists()? {
            check_directory(&directory)?;
            for path in [&key, &key.with_extension("pub")] {
                if private_file(path)?.is_none_or(|metadata| metadata.len() == 0) {
                    return Err(
                        "incomplete controller SSH key pair. Restore both files before continuing"
                            .into(),
                    );
                }
            }
            return Ok(key);
        }
        if !io::stdin().is_terminal() {
            return Err("run in a terminal to create a controller SSH key with ssh-keygen".into());
        }
        // Publish both files together. A rename cannot replace a nonempty key directory.
        let staging = self.data_dir.join(format!(".ssh-{}", process::id()));
        DirBuilder::new().mode(0o700).create(&staging)?;
        if let Err(error) = generate_key(&staging, &directory) {
            let _ = fs::remove_dir_all(&staging);
            return Err(error);
        }
        Ok(key)
    }
}

fn generate_key(staging: &Path, destination: &Path) -> Result<()> {
    let key = staging.join("id_ed25519");
    let keygen = if cfg!(target_os = "macos") {
        "/usr/bin/ssh-keygen"
    } else {
        "ssh-keygen"
    };
    let status = Command::new(keygen)
        .args(["-q", "-t", "ed25519", "-C", "Pectin controller", "-f"])
        .arg(&key)
        .env("SSH_ASKPASS_REQUIRE", "never")
        .status()?;
    if !status.success() {
        return Err(format!("ssh-keygen failed with {status}").into());
    }
    for path in [&key, &key.with_extension("pub")] {
        let file = File::open(path)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.sync_all()?;
    }
    fs::rename(staging, destination)?;
    Ok(())
}

fn check_directory(dir: &Path) -> Result<()> {
    let metadata = dir.symlink_metadata()?;
    if !metadata.is_dir() || metadata.permissions().mode() & 0o077 != 0 {
        return Err(format!("expected a private directory (0700) at {}", dir.display()).into());
    }
    Ok(())
}

fn private_file(path: &Path) -> Result<Option<fs::Metadata>> {
    let metadata = match path.symlink_metadata() {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_file() || metadata.permissions().mode() & 0o077 != 0 {
        return Err(format!("expected a private file (0600) at {}", path.display()).into());
    }
    Ok(Some(metadata))
}

// Lock a stable directory across atomic file replacements, including state changes
// accompanying a device removal. Configuration and data can share one directory.
fn lock(dir: &Path) -> Result<File> {
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    check_directory(dir)?;
    let directory = File::open(dir)?;
    directory.lock()?;
    Ok(directory)
}

fn read<T: DeserializeOwned + Default>(dir: &Path, name: &str) -> Result<T> {
    let path = dir.join(name);
    if private_file(&path)?.is_none() {
        return Ok(T::default());
    }
    check_directory(dir)?;
    // TOML diagnostics can quote the original line, including unintended secrets.
    toml::from_str(&fs::read_to_string(&path)?)
        .map_err(|_| format!("invalid controller settings in {}", path.display()).into())
}

fn write(dir: &Path, name: &str, settings: &impl Serialize) -> Result<()> {
    let text = toml::to_string_pretty(settings)?;
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    check_directory(dir)?;
    let temporary = dir.join(format!(".{name}.{}", process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)?;
    let result = (|| -> io::Result<()> {
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, dir.join(name))
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    Ok(result?)
}
