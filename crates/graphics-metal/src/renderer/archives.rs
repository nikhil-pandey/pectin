//! Build one renderer slice using the compiler flags shared with the native
//! comparisons. Translated from graphics/build.sh at 1d9bf3dc.
use super::{Result, llvm_config, query, run};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Build<'a> {
    project: &'a Path,
    arch: &'a str,
    out: PathBuf,
    rust_libs: PathBuf,
    clang: String,
    flags: &'a [OsString],
}

impl Build<'_> {
    fn dependencies(&self) -> Result<()> {
        let mut bazel = Command::new("bazelisk");
        bazel
            .current_dir(self.project)
            .args([
                "--ignore_all_rc_files",
                "build",
                "--lockfile_mode=error",
                "-c",
                "opt",
                "--repo_env=ASPECT_TOOLS_TELEMETRY=-all",
                "--action_env=MACOSX_DEPLOYMENT_TARGET=15.0",
            ])
            .arg(format!(
                "--symlink_prefix=build/graphics/{}/bazel-",
                self.arch
            ));
        if self.arch == "arm64" {
            bazel.arg("--@rules_rust//rust/settings:extra_rustc_flag=-Ctarget-cpu=cortex-a76");
        } else {
            bazel.arg("--platforms=@rules_rs//rs/platforms:x86_64-apple-darwin");
        }
        bazel.args([
            "//crates/graphics-compiler",
            "//crates/graphics-metal:device",
        ]);
        if self.arch == "arm64" {
            bazel.arg("//crates/graphics-metal");
        }
        run(&mut bazel)
    }

    fn fixed_programs(&self) -> Result<()> {
        let native = self.project.join("crates/graphics-metal/native");
        let shaders = self.project.join("graphics/metal/shaders");
        let tool = self.out.join("bin/compile-fixed");
        let libs = fs::read_to_string(self.out.join("mesa.libs"))?;
        run(Command::new(&self.clang)
            .args(self.flags)
            .arg("-I")
            .arg(&shaders)
            .arg(native.join("fixed.c"))
            .arg(native.join("nir.c"))
            .arg("-o")
            .arg(&tool)
            .arg(
                self.rust_libs
                    .join("graphics-metal/libpectin_graphics_metal.a"),
            )
            .arg(self.out.join("lib/libpectin_mesa.a"))
            .args(libs.split_ascii_whitespace()))?;
        // The ARM build generates and checks the shared header before either
        // architecture compiles the Objective-C device.
        run(Command::new(tool)
            .arg(shaders.join("programs.sha256"))
            .arg(self.out.join("generated/pectin_programs.h")))
    }

    fn compile(&self, source: &str, includes: &[PathBuf]) -> Result<PathBuf> {
        let path = self.project.join(source);
        let object = self
            .out
            .join("obj")
            .join(path.file_name().ok_or("missing filename")?)
            .with_extension("o");
        let mut cc = Command::new(&self.clang);
        cc.args(self.flags);
        for include in includes {
            cc.arg("-I").arg(include);
        }
        run(cc.arg("-c").arg(path).arg("-o").arg(&object))?;
        Ok(object)
    }

    fn archive(&self, name: &str, objects: &[PathBuf]) -> Result<()> {
        let output = self.out.join("lib").join(name);
        // libtool must never retain members left by an earlier source list.
        match fs::remove_file(&output) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error.into()),
        }
        run(Command::new("xcrun")
            .args(["libtool", "-static", "-o"])
            .arg(output)
            .args(objects))
    }

    fn renderer(&self) -> Result<()> {
        let mut objects = Vec::new();
        for source in [
            "crates/graphics-v3d/native/mfv3d_device_abi.c",
            "crates/graphics-v3d/native/mfv3d_shader_abi.c",
            "crates/graphics-v3d/native/mfv3d_job_abi.c",
            "crates/graphics-v3d/native/mfv3d_iokit_abi.c",
            "crates/graphics-compositor/native/compositor_abi.c",
            "crates/graphics-compositor/native/stream_abi.c",
        ] {
            objects.push(self.compile(source, &[])?);
        }
        // The Rust compiler archive already contains AIR, the compositor and V3D.
        objects.push(
            self.rust_libs
                .join("graphics-compiler/libpectin_graphics_compiler.a"),
        );
        self.archive("libmfv3d.a", &objects)?;
        run(Command::new("install")
            .args(["-m", "644"])
            .arg(
                self.rust_libs
                    .join("graphics-metal/libpectin_graphics_metal_device.a"),
            )
            .arg(self.out.join("lib/libpectin_graphics_metal_device.a")))
    }

    fn compiler(&self, clangxx: &str, sdk: &OsStr, machine: &str) -> Result<()> {
        let llvm = llvm_config();
        let includedir = query(&llvm, &["--includedir"])?;
        let includes = if self.arch == "arm64" {
            vec![PathBuf::from(includedir)]
        } else {
            vec![
                self.project.join("build/llvm/x86_64/include"),
                self.project.join("build/llvm/source/llvm/include"),
            ]
        };
        let entry = self.compile("crates/graphics-air/native/air_entry_abi.c", &includes)?;
        let math = self.compile("crates/graphics-air/native/air_math_abi.c", &[])?;
        let nir = self.compile("crates/graphics-air/native/air_nir_abi.c", &[])?;
        let passes = self.out.join("obj/air2nir_passes.o");
        // Match the LLVM build. The adapter links individual passes without PassBuilder.
        let mut cxx = Command::new(clangxx);
        cxx.args(machine.split_ascii_whitespace())
            .args(["-mmacosx-version-min=15.0", "-isysroot"])
            .arg(sdk)
            .args([
                "-O2",
                "-g",
                "-std=c++17",
                "-fno-rtti",
                "-fno-exceptions",
                "-DNDEBUG",
            ]);
        for include in &includes {
            cxx.arg("-I").arg(include);
        }
        run(cxx
            .arg("-c")
            .arg(self.project.join("graphics/compiler/air2nir_passes.cpp"))
            .arg("-o")
            .arg(&passes))?;
        let compiler = self.compile("crates/graphics-compiler/native/compiler_abi.c", &[])?;
        self.archive("libair2nir.a", &[entry, math, nir, passes, compiler])?;
        let libraries = if self.arch == "arm64" {
            query(
                &llvm,
                &[
                    "--link-static",
                    "--libs",
                    "core",
                    "bitreader",
                    "ipo",
                    "instcombine",
                    "scalaropts",
                    "transformutils",
                    "analysis",
                    "target",
                ],
            )?
        } else {
            self.project
                .join("build/llvm/lib/libllvm.a")
                .into_os_string()
                .into_string()
                .map_err(|_| "non-UTF-8 LLVM archive path")?
        };
        fs::write(self.out.join("llvm-static.libs"), format!("{libraries}\n"))?;
        Ok(())
    }
}

pub(crate) fn build(args: &[OsString]) -> Result<()> {
    let [project, arch, sdk, machine, flags @ ..] = args else {
        return Err("expected project, architecture, SDK, machine and C flags".into());
    };
    let project = Path::new(project);
    let arch = match arch.to_str() {
        Some(value @ ("arm64" | "x86_64")) => value,
        _ => return Err("expected arm64 or x86_64".into()),
    };
    let machine = machine.to_str().ok_or("invalid machine flags")?;
    if flags.is_empty() {
        return Err("missing C flags".into());
    }
    let graphics = project.join("build/graphics");
    let clang = query(OsStr::new("xcrun"), &["-f", "clang"])?;
    let clangxx = query(OsStr::new("xcrun"), &["-f", "clang++"])?;
    let build = Build {
        project,
        arch,
        out: graphics.join(if arch == "arm64" { "out" } else { arch }),
        rust_libs: graphics.join(arch).join("bazel-bin/crates"),
        clang,
        flags,
    };
    for folder in ["obj", "lib", "bin", "generated"] {
        fs::create_dir_all(build.out.join(folder))?;
    }
    build.dependencies()?;
    if arch == "arm64" {
        build.fixed_programs()?;
    }
    build.renderer()?;
    build.compiler(&clangxx, sdk, machine)
}
