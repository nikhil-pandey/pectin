//! Each process simulates one boot of the Rust EAN service against a GPT image.
//! Port of tests/drivers/nvstore_host_test.cpp at 51025ba4.
#![allow(
    unsafe_code,
    reason = "Darwin main, file-backed EAN service and simulated XNU objects"
)]

pub(crate) mod disk;
pub(crate) mod firmware;
pub(crate) mod locks;
pub(crate) mod registry;

use crate::ffi::store;
use core::ffi::{CStr, c_char, c_int, c_void};
use std::{println, string::String, vec};

type Object = *mut c_void;

// SAFETY: The fixture calls standard Darwin libc operations.
unsafe extern "C" {
    fn getenv(name: *const c_char) -> *const c_char;
    fn sscanf(input: *const c_char, format: *const c_char, ...) -> c_int;
    fn atoi(input: *const c_char) -> c_int;
}

fn env(name: &CStr) -> Option<&'static CStr> {
    // SAFETY: The fixture and its synchronous probe never mutate the environment.
    let value = unsafe { getenv(name.as_ptr()) };
    if value.is_null() {
        return None;
    }
    // SAFETY: getenv returned a NUL-terminated process-owned string.
    Some(unsafe { CStr::from_ptr(value) })
}

fn read(name: &[u8]) {
    let Some(bytes) = name.first_chunk::<4>() else {
        return;
    };
    let key = u32::from_be_bytes(*bytes);
    let name = String::from_utf8_lossy(name);
    let size = store::info(key, false);
    if size == 0 {
        println!("READ {name}: absent");
        return;
    }
    let mut data = vec![0; size as usize];
    // SAFETY: The buffer is writable for the complete reported size.
    let (rc, updates) = unsafe {
        (
            store::read(key, data.as_mut_ptr(), size),
            store::info(key, true),
        )
    };
    let fill = data[size as usize - 1];
    println!("READ {name}: rc={rc:x} size={size} fill=0x{fill:02x} updates={updates}");
}

// xART save writes P, creates C if absent and swaps the two.
fn save(pages: i32, fill: u32) {
    const P: u32 = u32::from_be_bytes(*b"xrtP");
    const C: u32 = u32::from_be_bytes(*b"xrtC");
    let size = (pages as u32).wrapping_mul(4096);
    let mut data = vec![fill as u8; size as usize];
    // SAFETY: The service consumes exactly size bytes synchronously, without
    // retaining the source. Keep the swap even after an injected error.
    let (p, c, swap) = unsafe {
        let p = store::write(P, data.as_mut_ptr(), size);
        let c = if store::info(C, false) == 0 {
            store::write(C, data.as_mut_ptr(), size)
        } else {
            0
        };
        (p, c, store::swap(C, P))
    };
    println!("SAVE fill=0x{fill:02x} pages={pages}: write P={p:x} write C={c:x} swap={swap:x}");
}

// SAFETY: The Darwin linker selects this main only in the hosted executable.
#[unsafe(no_mangle)]
unsafe extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    locks::check_guard();
    if argc < 2 {
        return 2;
    }
    // SAFETY: Darwin supplies argc NUL-terminated strings for the life of main.
    let args = unsafe { core::slice::from_raw_parts(argv, argc as usize) };
    // SAFETY: argv[1] is the file-backed disk path.
    if !disk::open(unsafe { CStr::from_ptr(args[1]) }) {
        return 2;
    }
    // SAFETY: One boot per process with synchronous service and driver callbacks.
    unsafe {
        // Synthetic IOService profile from kernel/interfaces/bindings.py.
        store::initialize_store(&[272, 0, 1, 22, 7]);
        if env(c"NO_DISK").is_none() {
            store::session::attached();
        }
        if let Some(root) = env(c"ROOT_RESOLVED") {
            let mut name = [0 as c_char; 32];
            let mut id = 0_u64;
            sscanf(
                root.as_ptr(),
                c"%31[^:]:%llx".as_ptr(),
                name.as_mut_ptr(),
                &mut id,
            );
            store::verify_root(id, name.as_ptr());
        }
    }
    firmware::report_identity();
    for &arg in &args[2..] {
        let mut pages = 0_i32;
        let mut fill = 0_u32;
        // SAFETY: argv strings are terminated and both scalar outputs match the format.
        if unsafe { sscanf(arg, c"save:%d:%x".as_ptr(), &mut pages, &mut fill) } == 2 {
            save(pages, fill);
        } else {
            // SAFETY: argv continues to own this argument.
            let arg = unsafe { CStr::from_ptr(arg) };
            if let Some(name) = arg.to_bytes().strip_prefix(b"read:") {
                read(name);
            }
        }
    }
    0
}
