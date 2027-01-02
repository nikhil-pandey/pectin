//! Link the reflection comparison and stitching workload without Mesa.
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod llvm;
mod metadata;
mod reflect;
mod stitch;
mod storage;
#[cfg(feature = "comparison")]
mod test_air_stitch;
#[cfg(feature = "comparison")]
mod zstd_stubs;
