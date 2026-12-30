//! Assemble the Metal renderer on the build Mac. Preserve the two archive
//! checks and library ordering from graphics/metal/build.py at 3b4a9627.

pub(crate) mod archives;

use std::env;
use std::error::Error;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const STUBS: &[&str] = &[
    "libobjc.A.tbd",
    "CoreFoundation.tbd",
    "Foundation.tbd",
    "IOSurface.tbd",
    "Metal.tbd",
];

const COMPOSITOR_HEADERS: &[&str] = &[
    "mfws.h",
    "batch.h",
    "color_nir.h",
    "display.h",
    "draw_plan.h",
    "drawing.h",
    "flight.h",
    "geometry.h",
    "order.h",
    "params.h",
    "picture.h",
    "pipeline.h",
    "pool.h",
    "recording.h",
    "render.h",
    "rings.h",
    "runtime.h",
    "scanout.h",
    "schedule.h",
    "stage.h",
    "storage.h",
    "submission.h",
    "upload.h",
    "validation.h",
    "stream.h",
];

const COMPILER_HEADERS: &[&str] = &[
    "mfcs.h",
    "mfcs_coarsen.h",
    "mfcs_dispatch.h",
    "mfcs_hoist.h",
    "mfcs_imageblock.h",
    "mfcs_pass.h",
    "mfcs_render.h",
    "mfcs_sample.h",
    "mfcs_shadow.h",
    "mfcs_texture.h",
    "mfcs_tmu.h",
];

fn modified(path: &Path) -> io::Result<SystemTime> {
    fs::metadata(path)
        .and_then(|data| data.modified())
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))
}

fn rust_sources(folder: &Path, inputs: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            rust_sources(&path, inputs)?;
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            inputs.push(path);
        }
    }
    Ok(())
}

fn check_archive(archive: &Path, inputs: &[PathBuf], hint: &str) -> Result<()> {
    let built = modified(archive)?;
    let mut stale = Vec::new();
    for path in inputs {
        if modified(path)? > built {
            stale.push(
                path.file_name()
                    .ok_or("missing source name")?
                    .to_string_lossy(),
            );
        }
    }
    if stale.is_empty() {
        return Ok(());
    }
    let name = archive
        .file_name()
        .ok_or("missing archive name")?
        .to_string_lossy();
    Err(format!(
        "{name} is older than {} — run make graphics first{hint}",
        stale.join(", ")
    )
    .into())
}

fn check_inputs(project: &Path, renderer: &Path, compiler: &Path) -> Result<()> {
    let graphics = project.join("graphics");
    let compositor = project.join("crates/graphics-compositor");
    let mut inputs = Vec::new();
    for name in COMPOSITOR_HEADERS {
        inputs.push(graphics.join("compositor").join(name));
    }
    for name in ["damage.h", "compositor_abi.c", "stream_abi.c"] {
        inputs.push(compositor.join("native").join(name));
    }
    rust_sources(&compositor.join("src"), &mut inputs)?;
    // Include the change that merged both Rust backends into the renderer.
    let recipe = graphics.join("build.sh");
    let archives = project.join("crates/graphics-metal/src/renderer/archives.rs");
    inputs.push(recipe.clone());
    inputs.push(archives.clone());
    inputs.retain(|p| p.exists());
    // The two adapters depend on the same Mesa traversal.
    let cursor = project.join("crates/graphics-v3d/native/nir_cursor.h");
    inputs.push(cursor.clone());
    check_archive(renderer, &inputs, " to avoid renderer ABI mismatch")?;

    let native = project.join("crates/graphics-compiler/native");
    let mut inputs = vec![recipe, archives, native.join("compiler_abi.c"), cursor];
    for entry in fs::read_dir(&native)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().ends_with("_pass.h") {
            inputs.push(entry.path());
        }
    }
    for name in COMPILER_HEADERS {
        inputs.push(graphics.join("compiler").join(name));
    }
    check_archive(compiler, &inputs, "")
}

fn run(command: &mut Command) -> Result<()> {
    let status = command.status()?;
    if !status.success() {
        return Err(format!("{:?} exited with {status}", command.get_program()).into());
    }
    Ok(())
}

fn query(tool: &OsStr, args: &[&str]) -> Result<String> {
    let output = Command::new(tool)
        .args(args)
        .stderr(Stdio::inherit())
        .output()?;
    if !output.status.success() {
        return Err(format!("{tool:?} exited with {}", output.status).into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn llvm_config() -> OsString {
    env::var_os("LLVM_CONFIG")
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/opt/homebrew/opt/llvm/bin/llvm-config".into())
}

struct Renderer<'a> {
    project: &'a Path,
    work: &'a Path,
    webkit: &'a Path,
    provider: &'a Path,
    principal: &'a str,
    interfaces: PathBuf,
}

impl Renderer<'_> {
    fn device(&self, arch: &str, object: &Path) -> Result<()> {
        let clang = env::var_os("PECTIN_CLANG")
            .unwrap_or_else(|| "/opt/homebrew/opt/llvm/bin/clang".into());
        let resource = query(&clang, &["-print-resource-dir"])?;
        let graphics = self.project.join("graphics");
        let metal = graphics.join("metal");
        // Both slices take generated headers from the ARM64 build.
        let build = self.project.join("build/graphics");
        let diagnostics =
            env::var("PECTIN_GRAPHICS_DIAGNOSTICS").unwrap_or_else(|_| "0".to_owned());
        let mut cc = Command::new(clang);
        cc.arg("-target").arg(format!("{arch}-apple-macos15.0"));
        if arch == "arm64" {
            cc.arg("-mcpu=cortex-a76");
        }
        cc.args(["-x", "objective-c", "-nostdinc", "-I"])
            .arg(self.interfaces.join("include"))
            .arg("-I")
            .arg(&metal)
            .arg("-isystem")
            .arg(Path::new(&resource).join("include"));
        for path in [
            metal.join("freestanding"),
            build.join("out/generated"),
            build.join("out/mesa-build/src/broadcom/cle"),
            build.join("mesa/src"),
        ] {
            cc.arg("-I").arg(path);
        }
        // lld cannot synthesize the Objective-C class selector stubs.
        cc.args([
            "-O2",
            "-fno-stack-protector",
            "-fno-builtin",
            "-DPECTIN_RUST_V3D_GRID",
        ])
        .arg(format!("-DPECTIN_GRAPHICS_DIAGNOSTICS={diagnostics}"))
        .args([
            "-fobjc-runtime=macosx-15.0",
            "-fno-objc-arc",
            "-fobjc-weak",
            "-fno-objc-msgsend-selector-stubs",
            "-fno-objc-msgsend-class-selector-stubs",
        ])
        .arg("-I")
        .arg(graphics.join("compositor"))
        .arg("-I")
        .arg(graphics.join("compiler"))
        .arg("-c")
        .arg(metal.join("device.m"))
        .arg("-o")
        .arg(object);
        run(&mut cc)
    }

    fn provider_object(&self) -> Result<PathBuf> {
        let object = self.work.join("hevc_provider_spi.arm64.o");
        let source = self
            .project
            .join("crates/hevc-videotoolbox/native/provider_spi.c");
        run(Command::new("xcrun")
            .args([
                "clang",
                "-std=gnu11",
                "-target",
                "arm64-apple-macos15.0",
                "-mcpu=cortex-a76",
                "-O2",
                "-I",
            ])
            .arg(self.webkit)
            .args([
                "-Wall",
                "-Wextra",
                "-Werror",
                "-fvisibility=hidden",
                "-fno-stack-protector",
                "-c",
            ])
            .arg(source)
            .arg("-o")
            .arg(&object))?;
        Ok(object)
    }

    fn link(&self, arch: &str) -> Result<()> {
        let output = self
            .project
            .join("build/graphics")
            .join(if arch == "arm64" { "out" } else { arch });
        let object = self.work.join(format!("device.{arch}.o"));
        self.device(arch, &object)?;

        let linker = env::var_os("PECTIN_LD64_LLD")
            .unwrap_or_else(|| "/opt/homebrew/opt/lld/bin/ld64.lld".into());
        let mut ld = Command::new(linker);
        // Export only the class looked up by Metal. A client's LLVM must
        // never share its weak C++ definitions with the plug-in.
        ld.args([
            "-arch",
            arch,
            "-platform_version",
            "macos",
            "15.0",
            "15.0",
            "-fixup_chains",
            "-bundle",
            "-adhoc_codesign",
            "-exported_symbol",
        ])
        .arg(format!("_OBJC_CLASS_$_{}", self.principal))
        .arg(&object)
        .arg("-load_hidden")
        .arg(output.join("lib/libpectin_graphics_metal_device.a"));
        if arch == "arm64" {
            ld.arg(self.provider_object()?)
                .arg("-load_hidden")
                .arg(self.provider);
        }

        let renderer = output.join("lib/libmfv3d.a");
        let compiler = output.join("lib/libair2nir.a");
        check_inputs(self.project, &renderer, &compiler)?;
        let sdk = query(OsStr::new("xcrun"), &["--sdk", "macosx", "--show-sdk-path"])?;
        let runtime = query(OsStr::new("xcrun"), &["clang", "-print-resource-dir"])?;
        let llvm = llvm_config();
        let libdir = query(&llvm, &["--libdir"])?;
        let libraries = fs::read_to_string(output.join("llvm-static.libs"))?;
        println!("[METAL] linking the AIR compute back end (mfcs, static LLVM) for {arch}");
        ld.arg(compiler)
            .arg(renderer)
            .arg(format!("-L{libdir}"))
            .args(libraries.split_whitespace())
            .arg(output.join("lib/libpectin_mesa.a"))
            .args(STUBS.iter().map(|name| self.interfaces.join(name)))
            .args([
                "-syslibroot",
                &sdk,
                "-framework",
                "IOKit",
                "-lexpat",
                "-lz",
                "-lc++",
                "-lSystem",
            ])
            .arg(Path::new(&runtime).join("lib/darwin/libclang_rt.osx.a"));
        println!(
            "[METAL] linking the V3D back end from {}",
            self.project.join("graphics").display()
        );
        run(ld
            .args(["-framework", "CoreFoundation", "-o"])
            .arg(self.work.join(format!("device.{arch}"))))
    }
}

fn architectures(mode: &OsStr) -> Result<&'static [&'static str]> {
    match mode.to_str() {
        Some("arm") => Ok(&["arm64"]),
        Some("intel") => Ok(&["arm64", "x86_64"]),
        _ => Err("expected arm or intel".into()),
    }
}

/// Link the requested slices before writing bundle metadata. Python signs
/// the complete bundle only after the universal executable passes inspection.
pub(crate) fn assemble(args: &[OsString]) -> Result<()> {
    let [project, work, mode, webkit, provider, resources @ ..] = args else {
        return Err(
            "expected project, working directory, mode, WebKit, provider and bundle".into(),
        );
    };
    let [bundle, name, principal, _, ..] = resources else {
        return Err("expected bundle, executable name, principal class and notice path".into());
    };
    if Path::new(name).file_name() != Some(name.as_os_str()) {
        return Err("invalid executable name".into());
    }
    link(project, work, mode, webkit, provider, principal)?;
    super::bundle::stage(resources)?;
    let output = Path::new(bundle).join("Contents/MacOS").join(name);
    merge(work, mode, output.as_os_str())
}

pub(crate) fn link(
    project: &OsStr,
    work: &OsStr,
    mode: &OsStr,
    webkit: &OsStr,
    provider: &OsStr,
    principal: &OsStr,
) -> Result<()> {
    let renderer = Renderer {
        project: Path::new(project),
        work: Path::new(work),
        webkit: Path::new(webkit),
        provider: Path::new(provider),
        principal: principal.to_str().ok_or("invalid Metal class name")?,
        interfaces: Path::new(project).join("crates/graphics-metal/native/renderer"),
    };
    let arches = architectures(mode)?;
    fs::create_dir_all(renderer.work)?;
    for arch in arches {
        renderer.link(arch)?;
    }
    Ok(())
}

pub(crate) fn merge(work: &OsStr, mode: &OsStr, output: &OsStr) -> Result<()> {
    let work = Path::new(work);
    let arches = architectures(mode)?;
    let arm64e = work.join("device.arm64e");
    super::prepare(work.join("device.arm64").as_os_str(), arm64e.as_os_str())?;
    let mut lipo = Command::new("xcrun");
    lipo.args(["lipo", "-create"]);
    for arch in arches {
        lipo.arg(work.join(format!("device.{arch}")));
    }
    run(lipo.arg(arm64e).arg("-output").arg(output))?;
    let reported = Command::new("xcrun")
        .args(["lipo", "-archs"])
        .arg(output)
        .stderr(Stdio::inherit())
        .output()?;
    if !reported.status.success() {
        return Err(format!("lipo exited with {}", reported.status).into());
    }
    let text = String::from_utf8(reported.stdout)?;
    let mut actual: Vec<_> = text.split_whitespace().collect();
    actual.sort_unstable();
    let mut expected = arches.to_vec();
    expected.push("arm64e");
    expected.sort_unstable();
    if actual != expected {
        return Err(format!("Unexpected Metal architectures: {}", text.trim()).into());
    }
    Ok(())
}
