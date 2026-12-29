//! Translate the file-backed instruction spans selected by kernel/fileset.py.

#![cfg_attr(not(test), no_main)]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod ffi;

use pectin_kernel_a76::Space;

fn convert() -> i32 {
    let mut buffer = [0; 4096 * 4];
    loop {
        let count = ffi::read(&mut buffer);
        if count == 0 {
            let failed = ffi::a76_input_error() != 0 || ffi::a76_flush() != 0;
            return i32::from(failed);
        }
        // Reject a truncated final block before writing any of it.
        let (words, tail) = buffer[..count].as_chunks_mut::<4>();
        if !tail.is_empty() {
            return 2;
        }
        for word in words {
            *word = Space::KernelImage
                .instruction(u32::from_le_bytes(*word))
                .to_le_bytes();
        }
        if ffi::write(&buffer[..count]) != count {
            return 3;
        }
    }
}
