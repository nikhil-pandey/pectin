//! Compare the real AIR, stitching replies and function constant dictionaries
//! written by tests/graphics/air_stitch/stitch_oracle.m. Only this executable
//! links the standalone reflection reader with the host's LLVM libraries.

use crate::stitch::inspection::{RawDeclaration, read_declarations, read_reply, type_size};
use std::ffi::{CStr, CString, OsStr, c_char, c_int};
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

fn before_nul(bytes: &[u8]) -> &[u8] {
    bytes.split(|&b| b == 0).next().unwrap_or_default()
}

// Apple's compiler leaves only the final eight-byte alignment padding
// unspecified. Keep comparing the full blob if the section is truncated.
fn used(reply: &[u8]) -> usize {
    if reply.len() < 0x50 {
        return reply.len();
    }
    let length = u64::from_le_bytes(reply[0x18..0x20].try_into().unwrap());
    0x50_usize.saturating_add(length as usize).min(reply.len())
}

fn check_reply(label: &str, name: &CStr, input: &[u8], expected: &[u8]) -> bool {
    let mut error = [0; 256];
    let Some(actual) = read_reply(input, name, &mut error) else {
        println!(
            "FAIL {label}: {}",
            String::from_utf8_lossy(before_nul(&error))
        );
        return false;
    };
    let n = used(expected);
    if actual.len() == expected.len() && actual[..n] == expected[..n] {
        return true;
    }
    let first = actual
        .iter()
        .zip(expected)
        .take_while(|(a, b)| a == b)
        .count();
    println!(
        "FAIL {label}: {} bytes vs Apple's {}, first difference at 0x{first:x}",
        actual.len(),
        expected.len()
    );
    false
}

fn check_constants(label: &str, input: &[u8], expected: &[u8]) -> bool {
    const EMPTY: RawDeclaration = RawDeclaration {
        name: [0; 64],
        index: 0,
        data_type: 0,
        size: 0,
        required: 0,
    };
    let mut declarations = [EMPTY; 256];
    let mut error = [0; 256];
    let count = read_declarations(input, &mut declarations, 256, &mut error);
    if count < 0 {
        println!(
            "FAIL {label} constants: {}",
            String::from_utf8_lossy(before_nul(&error))
        );
        return false;
    }
    let rows = &mut declarations[..(count as usize).min(256)];
    rows.sort_by_key(|d| d.index);
    let mut actual = Vec::new();
    for row in rows {
        let name = before_nul(&row.name);
        let mut line = format!("{:03} {} {} ", row.index, row.data_type, row.required).into_bytes();
        line.extend_from_slice(name);
        line.push(b'\n');
        if actual.len() + line.len() < 16384 {
            actual.extend_from_slice(&line);
        }
        let bytes = type_size(row.data_type);
        if bytes != row.size {
            println!(
                "FAIL {label} constant {}: size {}, MTLDataType {} has {bytes}",
                String::from_utf8_lossy(name),
                row.size,
                row.data_type
            );
            return false;
        }
    }
    let expected = before_nul(expected);
    if actual == expected {
        return true;
    }
    print!(
        "FAIL {label} constants differ from Metal's:\n--- AIR\n{}--- Metal\n{}",
        String::from_utf8_lossy(&actual),
        String::from_utf8_lossy(expected)
    );
    false
}

#[derive(Default)]
struct Counts {
    pass: u32,
    total: u32,
}

impl Counts {
    fn passed(&self) -> bool {
        self.pass != 0 && self.pass == self.total
    }
}

// Keep the original checker's snprintf limits, including room for the NUL.
fn path(base: &Path, file: &[u8], limit: usize) -> PathBuf {
    let mut name = base.as_os_str().as_bytes().to_vec();
    name.push(b'/');
    name.extend_from_slice(file);
    name.truncate(limit - 1);
    PathBuf::from(OsStr::from_bytes(&name))
}

fn check_directory(top: &Path) -> c_int {
    let Ok(sets) = fs::read_dir(top) else {
        eprintln!("test_air_stitch: no {}", top.display());
        return 1;
    };
    let mut replies = Counts::default();
    let mut constants = Counts::default();
    for set in sets.flatten() {
        let set = set.file_name();
        if set.as_bytes().starts_with(b".") {
            continue;
        }
        let folder = path(top, set.as_bytes(), 1024);
        let Ok(files) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in files.flatten() {
            let file = entry.file_name();
            let raw = file.as_bytes();
            let (name, extension, counts) = if let Some(name) = raw.strip_suffix(b".fcbc") {
                (name, &b".fcs"[..], &mut constants)
            } else if let Some(name) = raw.strip_suffix(b".bc") {
                (name, &b".refl"[..], &mut replies)
            } else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            let name = &name[..name.len().min(511)];
            let label = format!(
                "{}/{}",
                set.to_string_lossy(),
                String::from_utf8_lossy(name)
            );
            let input = fs::read(path(&folder, raw, 1400));
            let expected = fs::read(path(&folder, &[name, extension].concat(), 1400));
            counts.total += 1;
            let (Ok(input), Ok(expected)) = (input, expected) else {
                println!("FAIL {label}: missing files");
                continue;
            };
            let matched = if extension == b".fcs" {
                check_constants(&label, &input, &expected)
            } else {
                // Unix filenames cannot contain a NUL.
                let function = CString::new(name).unwrap();
                check_reply(&label, &function, &input, &expected)
            };
            counts.pass += u32::from(matched);
        }
    }
    println!("test_air_stitch: {}/{} PASS", replies.pass, replies.total);
    println!(
        "test_air_stitch: function constants {}/{} PASS",
        constants.pass, constants.total
    );
    c_int::from(!replies.passed() || !constants.passed())
}

/// # Safety
/// The system startup code supplies argc live, NUL-terminated argv entries.
// SAFETY: The local LLVM link uses this as the executable's only main.
#[allow(unsafe_code, reason = "the host C runtime owns the argument vector")]
#[unsafe(export_name = "main")]
unsafe extern "C" fn checker_main(argc: c_int, argv: *const *const c_char) -> c_int {
    if argc < 2 {
        eprintln!("usage: test_air_stitch <dir>");
        return 2;
    }
    // SAFETY: argc includes argv[1], which remains readable until main returns.
    let folder = unsafe { CStr::from_ptr(*argv.add(1)) };
    check_directory(Path::new(OsStr::from_bytes(folder.to_bytes())))
}
