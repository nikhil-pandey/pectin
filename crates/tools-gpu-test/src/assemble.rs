//! Build the ARM64 diagnostic and the CLIF archive shared by the offline
//! graphics fixtures. Translated from native/build.sh at 1d9bf3dc.
#![forbid(unsafe_code)]

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Error};
use std::path::Path;
use std::process::{Command, ExitCode};

fn run(command: &mut Command) -> io::Result<()> {
    let status = command.status()?;
    if !status.success() {
        return Err(Error::other(format!("{command:?} exited with {status}")));
    }
    Ok(())
}

fn assemble(project: &Path, flags: &[OsString]) -> io::Result<()> {
    let out = project.join("build/graphics/out");
    let work = project.join("build/tests/graphics");
    let mesa = project.join("build/graphics/mesa/src/broadcom");
    let tests = project.join("tests/graphics");
    let native = project.join("crates/tools-gpu-test/native");
    let rust = project.join("build/graphics/gpu-test/bazel-bin/crates/tools-gpu-test");
    let libraries = fs::read_to_string(out.join("mesa.libs"))?;
    fs::create_dir_all(&work)?;
    fs::create_dir_all(out.join("bin"))?;
    let clang = || {
        let mut command = Command::new("xcrun");
        command.current_dir(&work).arg("clang").args(flags);
        command
    };

    // Mesa uses both decoder tables even when the device is V3D 7.1.
    for (source, object, version) in [
        ("cle/v3d_decoder.c", "decoder.o", None),
        ("clif/clif_dump.c", "clif.o", None),
        ("clif/v3dx_dump.c", "dump42.o", Some(42)),
        ("clif/v3dx_dump.c", "dump71.o", Some(71)),
    ] {
        let mut cc = clang();
        if let Some(version) = version {
            cc.arg("-UV3D_VERSION")
                .arg(format!("-DV3D_VERSION={version}"));
        }
        run(cc
            .arg("-include")
            .arg(tests.join("clif_output.h"))
            .args(["-DWITH_LIBEXPAT", "-c"])
            .arg(mesa.join(source))
            .args(["-o", object]))?;
    }
    run(clang()
        .arg("-I")
        .arg(&tests)
        .arg("-c")
        .arg(project.join("crates/graphics-v3d/native/decoder_abi.c"))
        .args(["-o", "validation.o"]))?;
    run(Command::new("xcrun").current_dir(&work).args([
        "ar",
        "rcs",
        "libdiagnostics.a",
        "validation.o",
        "decoder.o",
        "clif.o",
        "dump42.o",
        "dump71.o",
    ]))?;

    // The diagnostic already embeds the Rust backend. Import only the four
    // native V3D adapters from the renderer build.
    let mut link = clang();
    link.arg("-Wl,-dead_strip")
        .arg("-DPECTIN_GPU_TEST")
        .arg(native.join("gpu_test_abi.c"))
        .arg(project.join("crates/graphics-v3d/native/fixture_abi.c"))
        .arg(rust.join("libpectin_tools_gpu_test.a"));
    for adapter in ["device", "job", "shader", "iokit"] {
        link.arg(out.join(format!("obj/mfv3d_{adapter}_abi.o")));
    }
    run(link
        .arg("libdiagnostics.a")
        .arg(out.join("lib/libpectin_mesa.a"))
        .args(libraries.split_ascii_whitespace())
        .args(["-framework", "IOKit", "-o"])
        .arg(out.join("bin/pectin-gpu-test")))
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [project, flags @ ..] if !flags.is_empty() && Path::new(project).is_absolute() => {
            assemble(Path::new(project), flags)
        }
        _ => Err(Error::other(
            "expected an absolute project path and C flags",
        )),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("GPU diagnostic build failed: {error}");
            ExitCode::FAILURE
        }
    }
}
