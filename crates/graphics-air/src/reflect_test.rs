//! Link reflection in isolation so the parity test needs no Mesa symbols.
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod llvm;
mod metadata;
mod reflect;
mod stitch;
mod storage;
