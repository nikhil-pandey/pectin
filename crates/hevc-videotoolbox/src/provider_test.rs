//! Build the provider against the scripted engine, software decoder and
//! VideoToolbox in tests/hevc/provider_parity.c, sharing all native layouts.
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[allow(
    dead_code,
    reason = "status values also come from the native test engine"
)]
mod engine_client;
mod framework;
mod hook;
mod provider;
mod provider_ffi;
mod sample_abi;
#[allow(
    dead_code,
    reason = "only the CMTime layout and status are used by the provider"
)]
mod software;
