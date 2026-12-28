//! Discover explicit OpenSSH names without resolving hosts or evaluating Match commands.
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::{Result, validate_recovery_host};

/// Return literal Host entries in case-insensitive order, retaining the first spelling.
pub fn aliases(config: Option<&Path>) -> Result<Vec<String>> {
    let mut hosts = Hosts::default();
    if let Some(path) = config {
        hosts.read(path, 0)?;
    } else {
        let path = home()?.join(".ssh/config");
        if path.try_exists()? {
            hosts.read(&path, 0)?;
        }
    }
    Ok(hosts.names.into_values().collect())
}

fn home() -> Result<PathBuf> {
    let home = env::var_os("HOME")
        .filter(|path| !path.is_empty())
        .ok_or("missing HOME")?;
    Ok(PathBuf::from(home))
}

#[derive(Default)]
struct Hosts {
    names: BTreeMap<String, String>,
    files: HashSet<(u64, u64)>,
}

impl Hosts {
    fn read(&mut self, path: &Path, depth: usize) -> Result<()> {
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if depth > 0 && error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(format!("cannot inspect {}: {error}", path.display()).into()),
        };
        if !metadata.is_file() {
            if depth == 0 {
                return Err(format!("expected a regular file: {}", path.display()).into());
            }
            return Ok(());
        }
        // A symlink or hard link can lead back to an already visited file.
        if !self.files.insert((metadata.dev(), metadata.ino())) {
            return Ok(());
        }
        if depth > 16 {
            return Err("too many nested SSH configuration files".into());
        }
        let contents = fs::read_to_string(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        for line in contents.lines() {
            let line = line.trim_start();
            let Some(end) = line.find([' ', '\t', '=']) else {
                continue;
            };
            let (keyword, values) = line.split_at(end);
            if keyword.eq_ignore_ascii_case("host") {
                for name in arguments(values) {
                    if validate_recovery_host(&name).is_ok() {
                        self.names.entry(name.to_ascii_lowercase()).or_insert(name);
                    }
                }
            } else if keyword.eq_ignore_ascii_case("include") {
                for pattern in arguments(values) {
                    for file in include_paths(&pattern)? {
                        self.read(&file, depth + 1)?;
                    }
                }
            }
        }
        Ok(())
    }
}

fn arguments(values: &str) -> Vec<String> {
    let values = values.trim_start();
    let mut chars = values.strip_prefix('=').unwrap_or(values).chars();
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => word.extend(chars.next()),
            _ if quote == Some(ch) => quote = None,
            _ if quote.is_some() => word.push(ch),
            '"' | '\'' => quote = Some(ch),
            '#' => break,
            ' ' | '\t' => {
                if !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
            }
            _ => word.push(ch),
        }
    }
    if !word.is_empty() && quote.is_none() {
        words.push(word);
    }
    words
}

// OpenSSH resolves relative paths in user configurations under ~/.ssh, even with -F.
// Support literal paths and one * in the final component, such as config.d/*.conf.
fn include_paths(pattern: &str) -> Result<Vec<PathBuf>> {
    if pattern.contains(['?', '[', '%', '$']) {
        return Ok(Vec::new());
    }
    let path = Path::new(pattern);
    let path = if path.is_absolute() {
        path.to_owned()
    } else if let Ok(rest) = path.strip_prefix("~") {
        home()?.join(rest)
    } else if pattern.starts_with('~') {
        return Ok(Vec::new());
    } else {
        home()?.join(".ssh").join(path)
    };
    let Some((before, suffix)) = pattern.split_once('*') else {
        return Ok(vec![path]);
    };
    if suffix.contains(['*', '/']) {
        return Ok(Vec::new());
    }
    let prefix = before.rsplit('/').next().unwrap();
    let directory = path.parent().unwrap();
    if !directory.try_exists()? {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.starts_with('.') && !prefix.starts_with('.') {
            continue;
        }
        if name
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.ends_with(suffix))
        {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}
