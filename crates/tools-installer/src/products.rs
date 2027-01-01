//! Produce the format 5 receipt for a new source build, as in prepare.py at 1082000a.

use crate::sha256;
use std::ffi::OsStr;
use std::fmt::Write;
use std::fs;
use std::io::{self, Error, ErrorKind};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

// Python sorts paths component by component. Its Unix filesystem decoder
// represents each undecodable byte as U+DC80..U+DCFF (surrogateescape).
fn sort_key(name: &OsStr) -> Vec<u32> {
    let mut key = Vec::new();
    for chunk in name.as_bytes().utf8_chunks() {
        key.extend(chunk.valid().chars().map(u32::from));
        key.extend(chunk.invalid().iter().map(|&byte| 0xdc00 + u32::from(byte)));
    }
    key
}

// Match json.dumps(ensure_ascii=True). Supplementary characters use a pair
// of UTF-16 escapes. Preserve each undecodable filename byte independently.
fn quote(path: &Path) -> String {
    let mut text = String::from("\"");
    for chunk in path.as_os_str().as_bytes().utf8_chunks() {
        let invalid = chunk.invalid().iter().map(|&byte| 0xdc00 + u16::from(byte));
        for unit in chunk.valid().encode_utf16().chain(invalid) {
            match u8::try_from(unit) {
                Ok(b'"') => text.push_str("\\\""),
                Ok(b'\\') => text.push_str("\\\\"),
                Ok(8) => text.push_str("\\b"),
                Ok(12) => text.push_str("\\f"),
                Ok(b'\n') => text.push_str("\\n"),
                Ok(b'\r') => text.push_str("\\r"),
                Ok(b'\t') => text.push_str("\\t"),
                Ok(byte @ b' '..=b'~') => text.push(char::from(byte)),
                _ => write!(text, "\\u{unit:04x}").unwrap(),
            }
        }
    }
    text.push('"');
    text
}

fn walk(root: &Path, directory: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut entries = fs::read_dir(root.join(directory))?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_cached_key(|entry| sort_key(&entry.file_name()));
    for entry in entries {
        let relative = directory.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk(root, &relative, paths)?;
        } else if kind.is_file() || kind.is_symlink() {
            // Never descend through a link. Reject it in order after hashing
            // the files that precede it in this tree.
            paths.push(relative);
        }
    }
    Ok(())
}

pub(crate) fn receipt(directory: &[u8], build: &str, translators: [&str; 2]) -> io::Result<String> {
    crate::check_build(build)?;
    let root = Path::new(OsStr::from_bytes(directory));
    let mut entries = Vec::new();
    let mut append = |relative: &Path| -> io::Result<()> {
        let digest =
            sha256::digest(|out| sha256::contents(out, &root.join(relative))).map_err(|error| {
                Error::new(
                    error.kind(),
                    format!("hashing {}: {error}", relative.display()),
                )
            })?;
        entries.push(format!("    {}: \"{digest}\"", quote(relative)));
        Ok(())
    };
    for folder in ["BOOT", "Library/GPUBundles/PectinMetal.bundle"] {
        let mut paths = Vec::new();
        if root.join(folder).is_dir() {
            walk(root, Path::new(folder), &mut paths)?;
        }
        for relative in paths {
            let path = root.join(&relative);
            let metadata = match path.symlink_metadata() {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            if metadata.is_symlink() {
                return Err(Error::other(format!(
                    "Unexpected link in runtime: {}",
                    path.display()
                )));
            }
            if metadata.is_file() {
                append(&relative)?;
            }
        }
    }

    // adapt.FILES names the two translators in receipt order. As in
    // adapt.translators, only a complete pair contributes to the receipt.
    for name in translators {
        if name.is_empty()
            || !Path::new(name)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        {
            return Err(Error::other("Expected a relative translator path"));
        }
    }
    let files = translators.map(|name| Path::new("Library/Apple/usr").join(name));
    if files.iter().all(|file| root.join(file).is_file()) {
        for file in files {
            append(&file)?;
        }
    }

    // Python's indent=2 leaves an empty object on one line and writes no
    // trailing newline. The build identifier is restricted to ASCII letters and digits.
    let mut document = format!("{{\n  \"format\": 5,\n  \"build\": \"{build}\",\n  \"sha256\": {{");
    if !entries.is_empty() {
        document.push('\n');
        document.push_str(&entries.join(",\n"));
        document.push_str("\n  ");
    }
    document.push_str("}\n}");
    Ok(document)
}
