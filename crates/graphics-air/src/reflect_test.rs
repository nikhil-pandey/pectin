//! Reflection and stitching share scripted AIR metadata without Mesa.
//! The comparison build reads Apple captures through the real LLVM library.
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

mod llvm;
mod metadata;
#[cfg(not(feature = "comparison"))]
mod reflect;
mod stitch;
mod storage;
#[cfg(feature = "comparison")]
mod test_air_stitch;
#[cfg(feature = "comparison")]
mod zstd_stubs;
