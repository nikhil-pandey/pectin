//! One firmware tree per invocation, then sd:<apfs 0|1>:<GUID or -> probes.
//! This Darwin fixture replaces tests/drivers/bootdev_host_test.cpp.
#![allow(
    unsafe_code,
    reason = "Darwin command line, UUIDs and the scripted kernel interfaces"
)]

use pectin_driver_sdhci::disk;
mod driver;
pub(crate) mod kpi;

use core::ffi::{CStr, c_char, c_int};
use core::ptr;
use std::env;
use std::ffi::{CString, OsStr};
use std::fs::File;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::vec::Vec;

const PAGE: usize = 16_384;

// Like Stage-1, provide a page-aligned address and a separate byte count.
// Zero padding makes the final volatile word readable for any file length.
#[repr(C, align(16384))]
struct Page([u8; PAGE]);

struct Firmware {
    pages: Vec<Page>,
    range: [u64; 2],
}

// SAFETY: The host links Darwin's stdio.h, stdlib.h and uuid/uuid.h.
unsafe extern "C" {
    fn sscanf(data: *const c_char, format: *const c_char, ...) -> c_int;
    fn strtoull(text: *const c_char, end: *mut *mut c_char, base: c_int) -> u64;
    fn uuid_parse(text: *const c_char, uuid: *mut [u8; 16]) -> c_int;
    fn uuid_generate(uuid: *mut [u8; 16]);
}

fn firmware(path: &CStr) -> Result<Option<Firmware>, ()> {
    if path == c"-" {
        return Ok(env::var_os("EMPTY_RANGE").map(|_| Firmware {
            pages: Vec::new(),
            range: [0; 2],
        }));
    }
    let mut file = File::open(OsStr::from_bytes(path.to_bytes())).map_err(|err| {
        std::eprintln!("open: {err}");
    })?;
    let size = file.metadata().map_err(|_| ())?.len();
    let count = size.checked_add(16).ok_or(())?.div_ceil(PAGE as u64) as usize;
    let mut pages = Vec::new();
    pages.try_reserve_exact(count).map_err(|_| ())?;
    let mut remaining = size as usize;
    for _ in 0..count {
        let len = remaining.min(PAGE);
        let mut page = Page([0; PAGE]);
        file.read_exact(&mut page.0[..len]).map_err(|_| ())?;
        pages.push(page);
        remaining -= len;
    }
    let recorded = if let Some(value) = env::var_os("RECORDED_SIZE") {
        let value = CString::new(value.as_bytes()).map_err(|_| ())?;
        // SAFETY: The C string lives through the base-0 parse. No end pointer is needed.
        unsafe { strtoull(value.as_ptr(), ptr::null_mut(), 0) }
    } else {
        size
    };
    let address = pages.as_ptr().expose_provenance() as u64;
    Ok(Some(Firmware {
        pages,
        range: [address, recorded],
    }))
}

fn probe(probe: &CStr) -> Result<(), ()> {
    let mut guid = [0 as c_char; 40];
    let mut apfs: c_int = 0;
    // SAFETY: The NUL-terminated input and fixed format supply one int
    // and at most 39 non-space bytes plus the terminating NUL.
    if unsafe {
        sscanf(
            probe.as_ptr(),
            c"sd:%d:%39s".as_ptr(),
            &raw mut apfs,
            guid.as_mut_ptr(),
        )
    } != 2
    {
        return Err(());
    }
    let kind = if apfs != 0 {
        c"7C3457EF-0000-11AA-AA11-00306543ECAC"
    } else {
        c"EBD0A0A2-B9E5-4433-87C0-68B6B72699C7"
    };
    let mut partition_type = [0; 16];
    let mut id = [0; 16];
    // SAFETY: Each destination holds exactly one UUID. Both textual inputs
    // are terminated and neither destination aliases the source strings.
    unsafe {
        uuid_parse(kind.as_ptr(), &mut partition_type);
        if CStr::from_ptr(guid.as_ptr()) == c"-" {
            uuid_generate(&mut id);
        } else {
            uuid_parse(guid.as_ptr(), &mut id);
        }
    }
    let disk = disk::inspect(partition_type, id, crate::startup::recorded());
    let verdict = if crate::startup::early(disk.has_apfs, disk.has_root) {
        "EARLY"
    } else {
        "DEFERRED"
    };
    std::println!("[harness] {} -> {verdict}", probe.to_string_lossy());
    Ok(())
}

fn run<'a>(mut args: impl Iterator<Item = &'a CStr>) -> Result<(), ()> {
    if let Some(tree) = firmware(args.next().ok_or(())?)? {
        kpi::FIRMWARE.set(tree).map_err(|_| ())?;
    }
    driver::init();
    for arg in args {
        probe(arg)?;
    }
    Ok(())
}

// SAFETY: The host executable's sole C entry point. Darwin supplies argc
// initialized pointers to process-lifetime NUL-terminated argument strings.
#[unsafe(no_mangle)]
unsafe extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    if argc < 2 {
        return 2;
    }
    // SAFETY: The entry contract above covers the array and every argument.
    let args = unsafe { core::slice::from_raw_parts(argv, argc as usize) };
    // SAFETY: The harness never mutates the strings or the argv array.
    let inputs = args[1..].iter().map(|s| unsafe { CStr::from_ptr(*s) });
    if run(inputs).is_ok() { 0 } else { 2 }
}
