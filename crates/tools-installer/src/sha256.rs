//! Stream source inputs and freshly built products into the host SHA-256 tool.

use std::fs::File;
use std::io::{self, Error, Write};
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};

pub(crate) fn contents(out: &mut impl Write, path: &Path) -> io::Result<()> {
    let mut file = File::open(path)
        .map_err(|error| Error::new(error.kind(), format!("{}: {error}", path.display())))?;
    io::copy(&mut file, out)?;
    Ok(())
}

pub(crate) fn digest(send: impl FnOnce(&mut ChildStdin) -> io::Result<()>) -> io::Result<String> {
    // Always close stdin and reap the child, even on a read error.
    let mut child = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let sent = send(&mut child.stdin.take().expect("piped stdin"));
    let result = child.wait_with_output()?;
    sent?;
    if !result.status.success() {
        return Err(Error::other(format!(
            "shasum failed with {}",
            result.status
        )));
    }
    let text = str::from_utf8(&result.stdout).map_err(Error::other)?;
    let key = text.split_ascii_whitespace().next().unwrap_or_default();
    if key.len() != 64 || !key.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::other("invalid SHA-256 output from shasum"));
    }
    Ok(key.to_owned())
}
