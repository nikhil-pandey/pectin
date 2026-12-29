//! Emit the original tests/hevc/contexts.c stream for byte comparison and the Makefile digest.

#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

use pectin_hevc_bitstream::{Fifo, Slice};
use std::io::{self, Write};
use std::mem::MaybeUninit;

#[allow(
    unsafe_code,
    reason = "The decoder FIFO accepts uninitialized command storage"
)]
fn commands(slice: &Slice) -> [u64; 40] {
    let mut entries = [MaybeUninit::new(0); 40];
    let mut count = 0;
    Fifo {
        entries: &mut entries,
        count: &mut count,
    }
    .contexts(slice);
    assert_eq!(count, 40);
    // SAFETY: Every entry starts initialized and Fifo::set only writes complete u64s.
    entries.map(|entry| unsafe { entry.assume_init() })
}

fn main() -> io::Result<()> {
    let mut output = io::BufWriter::new(io::stdout().lock());
    // B, P, I in the order emitted by the C workload.
    for kind in 0..=2 {
        for cabac_init in 0..=1 {
            for qp in i8::MIN..=i8::MAX {
                let slice = Slice {
                    kind,
                    cabac_init,
                    qp,
                    ..Slice::default()
                };
                for command in commands(&slice) {
                    output.write_all(&command.to_ne_bytes())?;
                }
            }
        }
    }
    output.flush()
}
