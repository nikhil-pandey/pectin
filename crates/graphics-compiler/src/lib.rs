//! Metal compute compiler support.

#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod compiler;
mod compiler_ffi;
mod shadow;
mod shadow_ffi;
mod zstd_stubs;
