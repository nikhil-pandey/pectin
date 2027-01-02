//! Each process simulates one boot of nvstore_ean.cpp against a GPT image.
//! Port of tests/drivers/nvstore_host_test.cpp at 51025ba4.
#![allow(
    unsafe_code,
    reason = "Darwin main, native EAN service and simulated XNU callbacks"
)]

mod disk;
mod firmware;
mod locks;
mod registry;

use core::ffi::{CStr, c_char, c_int, c_void};
use core::fmt::Write;
use core::ptr::null_mut;
use std::{println, string::String, vec};

type Object = *mut c_void;

// SAFETY: These functions come from Darwin libc or the production nvstore_ean.hpp.
// The three namespace functions are noexcept and use only scalars and pointers.
unsafe extern "C" {
    fn getenv(name: *const c_char) -> *const c_char;
    fn sscanf(input: *const c_char, format: *const c_char, ...) -> c_int;
    fn atoi(input: *const c_char) -> c_int;
    #[link_name = "_ZN6pectin7nvstore4initEv"]
    fn init();
    #[link_name = "_ZN6pectin7nvstore24on_startup_disk_attachedEv"]
    fn attach();
    #[link_name = "_ZN6pectin7nvstore11verify_rootEyPKc"]
    fn verify_root(id: u64, name: *const c_char);
    fn pectin_nv_ean_get_size(service: Object, key: u32) -> u32;
    fn pectin_nv_ean_get_update_count(service: Object, key: u32) -> u32;
    fn pectin_nv_ean_read(service: Object, key: u32, bytes: *mut u8, length: u32) -> u32;
    fn pectin_nv_ean_write(service: Object, key: u32, bytes: *mut u8, length: u32) -> u32;
    fn pectin_nv_ean_swap(service: Object, first: u32, second: u32) -> u32;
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

// The service uses strings, unsigned and signed integers, and padded hex.
// SAFETY: All %s arguments must address live NUL-terminated strings.
unsafe fn log(format: &CStr, arguments: &[u64]) {
    let mut output = String::new();
    let mut args = arguments.iter().copied();
    let mut bytes = format.to_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            output.push(char::from(byte));
            continue;
        }
        let mut width = 0;
        let value = args.next().unwrap_or(0);
        for spec in bytes.by_ref() {
            match spec {
                b'0'..=b'9' => {
                    width = width * 10 + usize::from(spec - b'0');
                    continue;
                }
                b'l' => continue,
                b's' => {
                    // SAFETY: The producer supplies a string for each %s.
                    let text = unsafe { CStr::from_ptr(value as *const c_char) };
                    output.push_str(&text.to_string_lossy());
                }
                b'x' => write!(output, "{value:0width$x}").unwrap(),
                b'u' => write!(output, "{value:0width$}").unwrap(),
                b'd' => write!(output, "{:0width$}", value as i64).unwrap(),
                other => output.push(char::from(other)),
            }
            break;
        }
    }
    std::print!("{output}");
}

// SAFETY: klog passes its format and synchronous stack array of argument words.
#[unsafe(export_name = "pectin_darwin_iolog_tramp")]
unsafe extern "C" fn iolog(format: *const c_char, args: *const u64, count: usize) {
    let words = if count == 0 {
        &[]
    } else {
        // SAFETY: The native array contains count initialized words.
        unsafe { core::slice::from_raw_parts(args, count) }
    };
    // SAFETY: klog retains every argument for the entire call.
    unsafe { log(CStr::from_ptr(format), words) }
}

fn read(name: &[u8]) {
    let Some(bytes) = name.first_chunk::<4>() else {
        return;
    };
    let key = u32::from_be_bytes(*bytes);
    let name = String::from_utf8_lossy(name);
    // SAFETY: EAN is initialized and ignores the service argument.
    let size = unsafe { pectin_nv_ean_get_size(null_mut(), key) };
    if size == 0 {
        println!("READ {name}: absent");
        return;
    }
    let mut data = vec![0; size as usize];
    // SAFETY: The buffer is writable for the complete reported size.
    let (rc, updates) = unsafe {
        (
            pectin_nv_ean_read(null_mut(), key, data.as_mut_ptr(), size),
            pectin_nv_ean_get_update_count(null_mut(), key),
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
        let p = pectin_nv_ean_write(null_mut(), P, data.as_mut_ptr(), size);
        let c = if pectin_nv_ean_get_size(null_mut(), C) == 0 {
            pectin_nv_ean_write(null_mut(), C, data.as_mut_ptr(), size)
        } else {
            0
        };
        (p, c, pectin_nv_ean_swap(null_mut(), C, P))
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
        init();
        if env(c"NO_DISK").is_none() {
            attach();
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
            verify_root(id, name.as_ptr());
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
