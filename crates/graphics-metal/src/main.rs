//! Build the renderer and its unsigned universal bundle on the build Mac.
#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

mod bundle;
mod renderer;
mod slice;

use std::{env, ffi::OsStr, fs, process::ExitCode};

fn prepare(input: &OsStr, output: &OsStr) -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = fs::read(input)?;
    slice::prepare_slice(&mut bytes)?;
    fs::write(output, bytes)?;
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (operation, result) = match args.as_slice() {
        [mode, args @ ..] if mode == "--archives" => ("archives", renderer::archives::build(args)),
        [mode, args @ ..] if mode == "--assemble" => ("assembly", renderer::assemble(args)),
        [mode, project, work, arch, webkit, provider, principal] if mode == "--link" => (
            "link",
            renderer::link(project, work, arch, webkit, provider, principal),
        ),
        [mode, ..] if mode == "--link" => (
            "link",
            Err("expected project, working directory, mode, WebKit, provider and principal".into()),
        ),
        [mode, work, arch, output] if mode == "--merge" => {
            ("merge", renderer::merge(work, arch, output))
        }
        [mode, ..] if mode == "--merge" => (
            "merge",
            Err("expected working directory, mode and output".into()),
        ),
        [mode, args @ ..] if mode == "--bundle" => ("bundle", bundle::stage(args)),
        [input, output] => ("slice", prepare(input, output)),
        _ => (
            "slice",
            Err("expected arm64 input and arm64e output".into()),
        ),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Metal {operation} preparation failed: {error}");
            ExitCode::FAILURE
        }
    }
}
