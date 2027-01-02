//! VideoCore VII backends for Pectin.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(any(test, feature = "hosted", panic = "unwind"))]
extern crate std;

// Keep the hosted panic runtime and its thread-local storage out of the ARM64e slice.
#[cfg(all(not(test), not(feature = "hosted"), panic = "abort"))]
#[panic_handler]
#[allow(
    unsafe_code,
    reason = "libSystem supplies abort for the native plug-in"
)]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: C's abort(void) takes no arguments and never returns.
    unsafe extern "C" {
        safe fn abort() -> !;
    }
    abort()
}

mod abi;
#[cfg(native_byte_dot)]
mod byte_dot;
#[cfg(native_command_list)]
mod command_list;
#[cfg(not(test))]
pub mod compiler {
    //! Rust interfaces for the Metal render compiler.
    pub use crate::compositor::{
        cover_job, create_buffer, destroy_buffer, destroy_job, has_room, initialize,
        initialize_iokit, set_cache_directory, use_user_cache,
    };
    pub use crate::compute_ffi::{Dispatch as ComputeDispatch, run_slice};
    #[cfg(all(feature = "compiler-test", feature = "hosted"))]
    pub use crate::decoder::depth_transfer;
    #[cfg(native_mfcs_test)]
    pub use crate::device_ffi::monotonic;
    pub use crate::device_ffi::record_compute;
    pub use crate::device_ffi::{
        append_trace, job_aspects, job_attachments, job_bbox_only, job_bounds, job_buffer_count,
        job_draw_count, job_first_target, job_store_bounds, job_tiles, now_ns, record_render_pass,
        record_setup, record_shadow_hit, record_shadow_miss, record_shadow_tfu, record_sync,
        set_job_tile_cover, tracing,
    };
    #[cfg(all(feature = "compiler-test", feature = "hosted"))]
    pub use crate::iokit::compiler::mip;
    pub use crate::iokit::compiler::{RenderQueue, iokit_operations};
    pub use crate::iokit::monotonic_us;
    #[cfg(native_shared_jobs)]
    pub use crate::iokit::shared;
    pub use crate::job::draw::{Draw, StencilFace, Target as DrawTarget, VertexBuffer};
    pub use crate::job::texture::SamplerState;
    pub use crate::job_ffi::draw::{draw_buffer_counts, encode_compiler_draw, set_draw_counter};
    pub use crate::job_ffi::finish::RenderCommands;
    pub use crate::job_ffi::render::{attach_compiler_aspects, compact_pool, prepare_pool};
    pub use crate::job_ffi::setup::{RenderConfig, begin_compiler_job};
    #[cfg(native_capture)]
    pub use crate::offline_ffi::capture;
    #[cfg(all(feature = "compiler-test", feature = "hosted"))]
    pub use crate::offline_ffi::compiler::{
        FragmentProgram, OfflineDevice, clear_compute_submissions, draw_packets, finish_tile_lists,
        indirect_mapping, offline_backend, set_offline_target, submitted_buffers,
    };
    #[cfg(native_mfcs_test)]
    pub use crate::offline_ffi::mfcs;
    pub use crate::shader::builder::{Builder, compiler_options};
    pub use crate::shader::ffi::{
        AirCache, ComputeStage, ComputeStorage, Fragment, LenderInputs, RenderStorage,
        VertexOutput, VertexStages, VertexWork, compatible, digest, inputs_equal,
        write_cache_behind,
    };
    #[cfg(any(feature = "compiler-test", feature = "diagnostic"))]
    pub use crate::shader::serialization::serialize_nir;
    pub use crate::shader::serialization::{Blob, deserialize as deserialize_nir, shader_options};
    pub use crate::shader::{
        Inputs as Prediction, NirAlu, NirMetadata, NirOptimization, NirPass, ShaderPrefix,
        half_to_float, make_temporary, set_variable_location, shader_outputs, traversal,
        variable_location, variable_mode, variable_type,
    };
    pub use crate::tiling::stencil_transfer;
}
#[cfg(not(test))]
pub mod compositor;
#[cfg(any(not(test), native_device_test))]
mod compute;
#[cfg(any(not(test), native_device_test))]
mod compute_ffi;
#[cfg(any(
    native_command_list,
    all(feature = "diagnostic", not(test)),
    all(feature = "compiler-test", feature = "hosted", not(test))
))]
mod decoder;
mod device;
mod device_ffi;
#[cfg(all(feature = "diagnostic", not(test)))]
pub mod diagnostic;
#[cfg(not(test))]
mod iokit;
#[cfg(any(not(test), native_device_test))]
mod job;
#[cfg(any(not(test), native_device_test))]
mod job_ffi;
#[cfg(native_device_test)]
#[path = "device_test/packets.rs"]
mod mesa_packets;
#[cfg(any(
    native_command_list,
    native_prepared_test,
    native_byte_dot,
    all(feature = "diagnostic", not(test))
))]
mod nir_builder;
mod offline;
mod offline_ffi;
#[cfg(not(test))]
mod qpu;
#[cfg(native_device_test)]
#[path = "device_test/commands.rs"]
mod reference_commands;
#[cfg(not(test))]
mod tiling;
#[cfg(native_failure_test)]
pub use offline_ffi::failures;
#[cfg(any(not(test), native_device_test))]
#[cfg_attr(
    test,
    allow(
        dead_code,
        reason = "the backend harness calls only the fragment key builder"
    )
)]
mod shader;

const BACKENDS: &[abi::Builtin] = &[
    #[cfg(not(native_failure_test))]
    offline_ffi::OFFLINE,
    #[cfg(native_failure_test)]
    failures::BACKEND,
    #[cfg(not(test))]
    iokit::ffi::IOKIT,
];
