//! Keep Darwin's printf rounding, field widths, and detail buffer limit.

use super::{finish_line, fprintf, log_file, statistics};
use crate::runtime::draws::{self, Count};
use core::ffi::{c_char, c_int};

// SAFETY: mach/mach_time.h and stdio.h. Each printf argument below uses
// the promoted Darwin type selected by its format string.
unsafe extern "C" {
    fn mach_absolute_time() -> u64;
    fn snprintf(bytes: *mut c_char, size: usize, format: *const c_char, ...) -> c_int;
}

fn details(row: &Count) -> [c_char; 160] {
    let mut bytes = [0; 160];
    let mut offset = 0;
    for (key, pixels) in row.details {
        if pixels == 0 || offset >= bytes.len() - 24 {
            break;
        }
        let tail = &mut bytes[offset..];
        // SAFETY: The nonempty suffix receives at most its length including
        // the terminator. A truncated final field ends the loop.
        let written = unsafe {
            snprintf(
                tail.as_mut_ptr(),
                tail.len(),
                c" %x:%llu".as_ptr(),
                key,
                pixels,
            )
        };
        if written < 0 {
            break;
        }
        offset += written as usize;
    }
    bytes
}

// SAFETY: The Metal encoder supplies the by-value RVG reason and detail
// declared in mfws.h. The reader never acquires the compositor mutex.
#[unsafe(no_mangle)]
extern "C" fn rv_gpu_note(reason: c_int, detail: u32, pixels: u64) {
    let Some(interval) = draws::record(reason as usize, detail, pixels, || {
        // SAFETY: This process clock takes no arguments and returns raw ticks.
        unsafe { mach_absolute_time() }
    }) else {
        return;
    };
    let gpu = &interval.rows[0];
    let stats = statistics();
    if let Some(file) = log_file() {
        // SAFETY: The open file lives until process exit. The report remains
        // terminated and stationary through this synchronous call.
        unsafe {
            fprintf(
                file,
                c"ws: %llu draws, GPU %llu draws %.1f%% of %llu px; %s".as_ptr(),
                interval.draws,
                gpu.draws,
                interval.percentage(gpu),
                interval.pixels,
                stats.text().as_ptr(),
            );
            finish_line(file);
        }
    }
    for (row, name) in interval.rows.iter().zip(draws::NAMES).skip(1) {
        if row.draws == 0 {
            continue;
        }
        let detail = details(row);
        if let Some(file) = log_file() {
            // SAFETY: The label and detail are terminated. Neither borrows
            // the live counters. The stream stays open for the entire line.
            unsafe {
                fprintf(
                    file,
                    c"  cpu %-18s %6llu draws %5.1f%% px  [detail:px%s]".as_ptr(),
                    name.as_ptr(),
                    row.draws,
                    interval.percentage(row),
                    detail.as_ptr(),
                );
                finish_line(file);
            }
        }
    }
}
