//! Read-only raw-disk check from tests/pi/raw_read.c at 0b0f89f6.
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

#[path = "raw_read/native.rs"]
mod native;

use native::Aligned;
use std::ffi::CString;
use std::fs::File;
use std::os::unix::ffi::OsStrExt;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

const PAGE: usize = 16_384;
const BYTES: usize = 65_536;
// The first three share no cache line. The last four are also off a 4-byte boundary.
const STARTS: [usize; 11] = [0, 64, 512, 4, 32, 60, 2052, 1, 2, 2050, 4095];

#[derive(Default)]
struct Results {
    damaged: u32,
    first: usize,
    errors: u32,
    reason: i32,
}

fn compare(disk: &File, from: i64, rounds: u32, buffer: &mut [u8], expected: &[u8]) -> Results {
    let mut results = Results::default();
    for _ in 0..rounds {
        // A byte that never arrives must differ from the reference.
        for (out, byte) in buffer.iter_mut().zip(expected) {
            *out = !byte;
        }
        if let Err(reason) = native::read_at(disk, buffer, from) {
            results.reason = reason;
            results.errors += 1;
            if results.errors == 10 {
                break;
            }
        } else if buffer != expected {
            if results.damaged == 0 {
                results.first = buffer
                    .iter()
                    .zip(expected)
                    .position(|(a, b)| a != b)
                    .unwrap();
            }
            results.damaged += 1;
        }
    }
    results
}

fn check(disk: &File, from: i64, rounds: u32) -> Result<bool, ()> {
    let mut reference = Aligned::<BYTES>::new()?;
    let mut again = Aligned::<BYTES>::new()?;
    let mut area = Aligned::<{ BYTES + 2 * PAGE }>::new()?;
    let expected = &mut reference.0;
    if native::read_at(disk, expected, from).is_err() {
        native::perror(c"reference read");
        return Err(());
    }

    let mut failed = false;
    for start in STARTS {
        // Only the worker touches these two bytes. They border the same area
        // passed to pread, including when a neighbor shares a cache line with it.
        let (prefix, rest) = area.0.split_at_mut(PAGE + start);
        let (buffer, suffix) = rest.split_at_mut(BYTES);
        let before = prefix.last_mut().unwrap();
        let after = &mut suffix[0];
        let stop = AtomicBool::new(false);
        let (results, lost) = thread::scope(|scope| {
            let worker = thread::Builder::new()
                .spawn_scoped(scope, || native::write_beside(before, after, &stop))
                .map_err(|_| ())?;
            let results = compare(disk, from, rounds, buffer, expected);
            stop.store(true, Ordering::SeqCst);
            worker.join().map(|lost| (results, lost)).map_err(|_| ())
        })?;
        print!(
            "start {start:4}: {} of {rounds} reads damaged",
            results.damaged
        );
        if results.damaged != 0 {
            print!(", first at byte {}", results.first);
        }
        if results.errors != 0 {
            print!(
                ", {} failed ({})",
                results.errors,
                native::error_text(results.reason)
            );
        }
        if lost != 0 {
            print!(", {lost} writes beside the buffer lost");
        }
        println!();
        failed |= results.damaged != 0 || results.errors != 0 || lost != 0;
    }

    if native::read_at(disk, &mut again.0, from).is_err() || &again.0 != expected {
        println!("The range changed during the test. Choose another one.");
        return Err(());
    }
    Ok(failed)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() < 3 {
        eprintln!(
            "usage: {} /dev/rdiskN <MiB from the start> [rounds]",
            args[0].to_string_lossy()
        );
        return ExitCode::from(2);
    }
    let from = native::offset(&args[2]);
    let rounds = args.get(3).map_or(2000, |value| native::rounds(value));
    let name = CString::new(args[1].as_bytes()).unwrap();
    let Ok(disk) = File::open(&args[1]) else {
        native::perror(&name);
        return ExitCode::from(2);
    };
    match check(&disk, from, rounds) {
        Ok(failed) => {
            println!("{}", if failed { "FAIL" } else { "PASS" });
            ExitCode::from(u8::from(failed))
        }
        Err(()) => ExitCode::from(2),
    }
}
