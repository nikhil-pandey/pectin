//! Offline AIR survey and function-constant checks from test_air2nir.c and
//! test_air2nir_fc.c. Keep the survey's two translations per module and
//! compile the all-ones variant first.
use crate::compiler::{Info, Varyings};
use crate::llvm::ir::specialize::Constants;
use crate::stitch::constants::LIMIT;
use abi::{Log, Shader};
use pectin_graphics_v3d::diagnostic::Context;
use std::ffi::{CString, OsString};
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::vec::Vec;

mod abi;

// Mesa stages, checked in air_entry_abi.c.
const VERTEX: i32 = 0;
const COMPUTE: i32 = 5;

macro_rules! check {
    ($failures:expr, $condition:expr, $($message:tt)*) => {
        if !$condition {
            *$failures += 1;
            std::eprintln!("FAIL {}:{}: {}", file!(), line!(), format_args!($($message)*));
        }
    };
}

mod quad;

// Preserve snprintf's 1024-byte path buffer, including the separator and
// terminator, and allow arbitrary non-UTF-8 directory entries.
fn path(dir: &Path, name: &[u8], suffix: &[u8]) -> PathBuf {
    let mut bytes = [dir.as_os_str().as_bytes(), b"/", name, suffix].concat();
    bytes.truncate(1023);
    PathBuf::from(OsString::from_vec(bytes))
}

fn translate<'a>(
    device: &'a Context,
    dir: &Path,
    name: &[u8],
    constants: Option<&Constants>,
    varyings: &mut Varyings,
) -> Result<(Shader<'a>, Info), Vec<u8>> {
    let filename = path(dir, name, b".bc");
    let bytes = fs::read(&filename).map_err(|_| {
        let mut error = [b"cannot read ".as_slice(), filename.as_os_str().as_bytes()].concat();
        error.truncate(255);
        error
    })?;
    let entry = CString::new(name).expect("directory entry");
    Shader::translate(device, &bytes, &entry, constants, varyings)
}

fn check_constants(device: &Context, dir: &Path, log: &Log, failures: &mut u32) {
    let on = Constants::ones(1);
    let name = "fc_null_fragment";
    for (values, label, targets, buffers) in [
        (None, "has_tables unset", 0x1, 0x5),
        (Some(&on), "has_tables = true", 0x2, 0x7),
    ] {
        let (shader, info) = match translate(
            device,
            dir,
            name.as_bytes(),
            values,
            &mut Varyings::default(),
        ) {
            Ok(pair) => pair,
            Err(error) => {
                check!(
                    failures,
                    false,
                    "{name} ({label}): {}",
                    std::string::String::from_utf8_lossy(&error)
                );
                continue;
            }
        };
        check!(
            failures,
            info.render_target_mask == targets,
            "{name} ({label}): render targets 0x{:x}, want 0x{targets:x}",
            info.render_target_mask
        );
        check!(
            failures,
            info.buffer_mask == buffers,
            "{name} ({label}): buffers 0x{:x}, want 0x{buffers:x}",
            info.buffer_mask
        );
        let count = shader.compile(&info, log);
        check!(
            failures,
            count.is_some(),
            "{name} ({label}): QPU compile failed"
        );
        let status = if count.is_some() { "OK  " } else { "FAIL" };
        std::println!(
            "{status} {name} ({label}): render targets 0x{:x}, buffers 0x{:x}, {} QPU instructions",
            info.render_target_mask,
            info.buffer_mask,
            count.unwrap_or_default()
        );
    }
}

fn names(dir: &Path) -> io::Result<Vec<Vec<u8>>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir)? {
        let bytes = entry?.file_name().into_vec();
        if let Some(name) = bytes.strip_suffix(b".bc").filter(|name| !name.is_empty()) {
            entries.push(name.to_vec());
            if entries.len() == 512 {
                break;
            }
        }
    }
    entries.sort();
    Ok(entries)
}

fn heading(out: &mut File, label: &[u8], name: &[u8]) -> io::Result<()> {
    out.write_all(label)?;
    out.write_all(name)?;
    out.write_all(&[b' '; 40][name.len().min(40)..])
}

fn survey(
    device: &Context,
    dir: &Path,
    out: &mut File,
    log: &Log,
    failures: &mut u32,
) -> io::Result<()> {
    let entries = match names(dir) {
        Ok(entries) => entries,
        Err(error) => {
            std::eprintln!("{}: {error}", dir.display());
            *failures += 1;
            return Ok(());
        }
    };
    let n = entries.len();
    let (mut ok, mut ok1, mut qok, mut qok1) = (0, 0, 0, 0);
    let ones = Constants::ones(LIMIT);
    for name in entries {
        let plain = translate(device, dir, &name, None, &mut Varyings::default());
        let all = translate(device, dir, &name, Some(&ones), &mut Varyings::default());
        let detail = match all {
            Ok((shader, info)) => {
                ok1 += 1;
                log.append(b"== ");
                log.append(&name);
                log.append(b" (all constants = 1) ==\n");
                if shader.compile(&info, log).is_some() {
                    qok1 += 1;
                    b"OK, compiles to QPU".to_vec()
                } else {
                    b"OK, QPU COMPILE FAILED (air_compile.txt)".to_vec()
                }
            }
            Err(error) => error,
        };
        match plain {
            Ok((shader, info)) => {
                let [low, high] = info.function_constants;
                if low | high != 0 {
                    heading(out, b"      ", &name)?;
                    write!(
                        out,
                        " function constants 0x{high:x}{low:016x}; all-ones variant: "
                    )?;
                    out.write_all(&detail)?;
                    writeln!(out)?;
                }
                ok += 1;
                log.append(b"== ");
                log.append(&name);
                log.append(b" ==\n");
                let count = shader.compile(&info, log);
                let (stage, suffix) = match info.stage {
                    VERTEX => ("vertex", " (render VS)"),
                    COMPUTE => ("kernel", " (compute)"),
                    _ => ("fragment", ""),
                };
                let fetch = if info.fb_fetch_mask != 0 {
                    ", framebuffer fetch"
                } else {
                    ""
                };
                heading(out, b"OK    ", &name)?;
                write!(
                    out,
                    " {stage}, {} LLVM instructions, {} blocks, {} phis{fetch} -> ",
                    info.instructions, info.blocks, info.phis
                )?;
                if let Some(count) = count {
                    qok += 1;
                    writeln!(out, "{count} QPU instructions{suffix}")?;
                } else {
                    writeln!(out, "QPU COMPILE FAILED (see air_compile.txt)")?;
                }
            }
            Err(error) => {
                heading(out, b"TODO  ", &name)?;
                out.write_all(b" ")?;
                out.write_all(&error)?;
                writeln!(out)?;
                heading(out, b"      ", &name)?;
                out.write_all(b" all-ones variant: ")?;
                out.write_all(&detail)?;
                writeln!(out)?;
            }
        }
    }
    writeln!(
        out,
        "{ok} of {n} functions translate (function constants unset), {qok} compile to QPU; all constants = 1: {ok1} translate, {qok1} compile"
    )?;
    std::println!(
        "AIR survey ({}): {ok} of {n} functions translate to NIR and {qok} compile to QPU code; with all function constants = 1: {ok1} / {qok1} (details in air_survey.txt)",
        dir.display()
    );
    Ok(())
}

fn run(device: &Context, dir: &Path, output: &Path, constants: bool) -> io::Result<i32> {
    let mut failures = 0;
    if constants {
        let log = Log::create(Path::new("/dev/null"))?;
        check_constants(device, dir, &log, &mut failures);
        if failures == 0 {
            std::println!("PASSED");
        } else {
            std::println!("FAILED: {failures} failure(s)");
        }
    } else {
        {
            let mut out = File::create(path(output, b"air_survey.txt", b""))?;
            let log = Log::create(&path(output, b"air_compile.txt", b""))?;
            survey(device, dir, &mut out, &log, &mut failures)?;
        }
        if !quad::run(device, dir, output, &mut failures)? {
            return Ok(1);
        }
        let status = if failures == 0 { "PASSED" } else { "FAILED" };
        std::println!(
            "{status}: {failures} failure(s); outputs in {}/",
            output.display()
        );
    }
    Ok(i32::from(failures != 0))
}
