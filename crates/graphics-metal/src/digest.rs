//! Use the same host SHA-256 tool as the Mesa, LLVM and TF-A builds.
#![forbid(unsafe_code)]

use std::io::{self, Error, Write};
use std::process::{Command, Stdio};

pub(crate) fn sha256(bytes: &[u8]) -> io::Result<String> {
    let mut child = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let sent = child.stdin.take().expect("piped stdin").write_all(bytes);
    let output = child.wait_with_output()?;
    sent?;
    if !output.status.success() {
        return Err(Error::other(format!(
            "shasum failed with {}",
            output.status
        )));
    }
    let text = str::from_utf8(&output.stdout).map_err(Error::other)?;
    let hash = text.split_ascii_whitespace().next().unwrap_or_default();
    if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::other("invalid SHA-256 output"));
    }
    Ok(hash.to_string())
}
