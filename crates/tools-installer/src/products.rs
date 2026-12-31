//! Enumerate one product tree for a freshly built format 5 receipt.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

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

fn walk(directory: &Path, paths: &mut Vec<u8>) -> io::Result<()> {
    let mut entries = fs::read_dir(directory)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_cached_key(|entry| sort_key(&entry.file_name()));
    for entry in entries {
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk(&entry.path(), paths)?;
        } else if kind.is_file() || kind.is_symlink() {
            // Never descend through a link. Return it at its sorted position
            // so Python rejects it after checking all preceding files.
            paths.extend_from_slice(entry.path().as_os_str().as_bytes());
            paths.push(0);
        }
    }
    Ok(())
}

pub(crate) fn list(directory: &[u8]) -> io::Result<Vec<u8>> {
    let directory = Path::new(OsStr::from_bytes(directory));
    let mut paths = Vec::new();
    if directory.is_dir() {
        walk(directory, &mut paths)?;
    }
    Ok(paths)
}
