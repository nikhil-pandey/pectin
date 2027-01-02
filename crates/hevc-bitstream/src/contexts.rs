//! Emit the CABAC command stream checked by the Makefile digest.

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

fn emit(mut output: impl Write) -> io::Result<()> {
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

fn main() -> io::Result<()> {
    emit(io::BufWriter::new(io::stdout().lock()))
}

#[cfg(test)]
#[path = "decoder_test/contexts.rs"]
mod expected;

#[test]
fn context_stream() {
    let mut stream = Vec::new();
    emit(&mut stream).unwrap();
    assert_eq!(stream.len(), 491_520);
    // Context column order in the B, P and I passes, with and without the swap.
    for (case, bytes) in stream.as_chunks::<320>().0.iter().enumerate() {
        let column = [0, 1, 1, 0, 2, 2][case / 256];
        let qp = (case % 256) as i32 - 128;
        for (actual, word) in bytes
            .as_chunks::<8>()
            .0
            .iter()
            .zip(expected::commands(column, qp))
        {
            assert_eq!(*actual, word.to_ne_bytes(), "case {case}, QP {qp}");
        }
    }
}
