//! Shared LP64 records from graphics/v3d/mfv3d.h.
//!
//! Tables may supply only the callbacks used by a particular operation.
//! Keep every function pointer nullable, including the legacy allocator.
#![forbid(unsafe_code)]

use core::ffi::{c_char, c_void};
use core::mem::{align_of, offset_of, size_of};

pub(crate) const MAX_JOB_BOS: usize = 64;

pub(crate) use pectin_graphics_layout::transfer::{Buffer, SubmitTfu};

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct SubmitCl {
    pub bcl_start: u32,
    pub bcl_end: u32,
    pub rcl_start: u32,
    pub rcl_end: u32,
    pub qma: u32,
    pub qms: u32,
    pub qts: u32,
    pub flags: u32,
    pub bo_handles: [u32; MAX_JOB_BOS],
    pub bo_handle_count: u32,
    pub bo_nosync_mask: u64,
    pub bo_upload_bytes: [u32; MAX_JOB_BOS],
    pub prefer_userspace_sync: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct SubmitCsd {
    pub cfg: [u32; 7],
    pub cfg7: u32,
    pub bo_handles: [u32; MAX_JOB_BOS],
    pub bo_handle_count: u32,
    pub bo_pre_nosync_mask: u64,
    pub bo_post_nosync_mask: u64,
}

// A copied table exercises the same callback selection in the device
// workload. Its allocator and query functions are ordinary Rust functions.
macro_rules! backend_callback {
    ($name:ident($($ty:ty),*) $(-> $result:ty)?) => {
        #[cfg(native_device_test)]
        type $name = unsafe fn($($ty),*) $(-> $result)?;
        #[cfg(not(native_device_test))]
        type $name = unsafe extern "C" fn($($ty),*) $(-> $result)?;
    };
}
backend_callback!(Allocate(*mut c_void, u32, *const c_char, *mut Buffer) -> bool);
backend_callback!(AllocateEx(*mut c_void, u32, *const c_char, bool, *mut Buffer) -> bool);
backend_callback!(Release(*mut c_void, *mut Buffer));
backend_callback!(GetParam(*mut c_void, u32, *mut u64) -> bool);

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct BackendOps {
    pub bo_alloc: Option<Allocate>,
    pub bo_alloc_ex: Option<AllocateEx>,
    pub bo_free: Option<Release>,
    pub bo_sync: Option<unsafe extern "C" fn(*mut c_void, *const Buffer) -> bool>,
    pub submit_cl: Option<unsafe extern "C" fn(*mut c_void, *const SubmitCl) -> bool>,
    pub submit_tfu: Option<unsafe extern "C" fn(*mut c_void, *const SubmitTfu) -> bool>,
    pub submit_csd: Option<unsafe extern "C" fn(*mut c_void, *const SubmitCsd) -> bool>,
    pub wait_idle: Option<unsafe extern "C" fn(*mut c_void) -> bool>,
    pub get_param: Option<GetParam>,
}

// Native clients can copy an ops table and override individual callbacks.
// Match only our two exported static tables. Never compare function addresses,
// since the linker can fold identical callback code.
pub(crate) struct Builtin {
    pub table: &'static BackendOps,
    pub allocate: unsafe fn(*mut c_void, u32, bool, *mut Buffer) -> bool,
    pub release: unsafe fn(*mut c_void, *mut Buffer),
    pub param: unsafe fn(*mut c_void, u32) -> Option<u64>,
    pub submit_csd: unsafe fn(*mut c_void, *const SubmitCsd) -> bool,
    #[cfg(not(test))]
    pub sync: Option<unsafe fn(*mut c_void, *const Buffer) -> bool>,
    pub submit_cl: unsafe fn(*mut c_void, *const SubmitCl) -> bool,
    pub submit_tfu: unsafe fn(*mut c_void, *const SubmitTfu) -> bool,
}

impl BackendOps {
    pub fn builtin(&self) -> Option<&'static Builtin> {
        crate::BACKENDS
            .iter()
            .find(|backend| core::ptr::eq(backend.table, self))
    }
}

// Selected fields from Mesa 26.3.2 src/broadcom/common/v3d_device_info.h.
// Copyright © 2016 Broadcom. SPDX-License-Identifier: MIT.
// See third_party/licenses/mesa.txt. mfv3d_shader_abi.c checks every offset
// consumed by Rust. The opaque ranges include Mesa's padding bytes.
#[repr(C)]
pub(crate) struct DeviceInfo {
    pub version: u8,
    pub revision: u8,
    _configuration: [core::mem::MaybeUninit<u8>; 2],
    pub vpm_size: core::mem::MaybeUninit<i32>,
    pub qpu_count: i32,
    _capabilities: [core::mem::MaybeUninit<u8>; 4],
    pub clipper_xy_granularity: core::mem::MaybeUninit<f32>,
    pub cle_readahead: u32,
    _limits: [core::mem::MaybeUninit<u8>; 12],
}

impl DeviceInfo {
    pub(crate) fn at_least(&self, version: u8, revision: u8) -> bool {
        (self.version, self.revision) >= (version, revision)
    }
}

const _: () = {
    assert!(size_of::<DeviceInfo>() == 36 && align_of::<DeviceInfo>() == 4);
    assert!(offset_of!(DeviceInfo, version) == 0 && offset_of!(DeviceInfo, revision) == 1);
    assert!(offset_of!(DeviceInfo, vpm_size) == 4);
    assert!(offset_of!(DeviceInfo, qpu_count) == 8 && offset_of!(DeviceInfo, cle_readahead) == 20);
    assert!(offset_of!(DeviceInfo, clipper_xy_granularity) == 16);
};

// Mesa 26.3.2 src/broadcom/compiler/v3d_compiler.h, Copyright © 2016 Broadcom.
// SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
// All stages share this prefix. Keep flags as bytes when reading cached
// records and leave unused fields opaque. The uniform arrays are owned by
// the program's ralloc root and can be null for an empty list.
#[repr(C)]
pub(crate) struct UniformList {
    pub contents: *mut u8,
    pub data: *mut u8,
    pub count: u32,
}

#[repr(C)]
pub(crate) struct ProgramData {
    pub uniforms: UniformList,
    pub spill_size: u32,
    pub tmu_spills: u32,
    pub tmu_fills: u32,
    _counters: [core::mem::MaybeUninit<u8>; 8],
    pub compile_strategy_idx: u8,
    pub threads: u8,
    pub single_seg: u8,
    _dirty: core::mem::MaybeUninit<u8>,
    pub has_control_barrier: u8,
    _addresses: core::mem::MaybeUninit<u8>,
}

#[repr(C)]
pub(crate) struct VertexData {
    pub base: ProgramData,
    pub uses_iid: u8,
    pub uses_biid: u8,
    pub uses_vid: u8,
    pub vattr_sizes: [u8; 16],
    pub vpm_input_size: u32,
    pub vpm_output_size: u32,
    _segments: [core::mem::MaybeUninit<u8>; 2],
    pub writes_psiz: u8,
    _locations: [core::mem::MaybeUninit<u8>; 257],
}

#[repr(C)]
pub(crate) struct GeometryData {
    pub base: ProgramData,
    pub uses_pid: u8,
    _sizes: [core::mem::MaybeUninit<u8>; 16],
    pub num_inputs: u8,
    pub input_slots: [u8; 64],
    _output: [core::mem::MaybeUninit<u8>; 8],
    pub num_invocations: u8,
    pub writes_psiz: u8,
}

#[repr(C)]
pub(crate) struct FragmentData {
    pub base: ProgramData,
    pub uses_pid: u8,
    pub input_slots: [u8; 64],
    pub flat: [u32; 3],
    pub noperspective: [u32; 3],
    pub centroid: [u32; 3],
    pub num_inputs: u8,
    pub writes_z: u8,
    pub writes_z_from_fep: u8,
    pub disable_ez: u8,
    pub uses_center_w: u8,
    pub implicit_varyings: u8,
    pub wait_first: u8,
    pub force_per_sample_msaa: u8,
}

#[repr(C)]
pub(crate) struct ComputeData {
    pub base: ProgramData,
    pub shared_size: u32,
    pub local_size: [u16; 3],
    pub can_use_supergroups: u8,
}

const _: () = {
    assert!(size_of::<UniformList>() == 24 && offset_of!(UniformList, count) == 16);
    assert!(size_of::<ProgramData>() == 56 && align_of::<ProgramData>() == 8);
    assert!(offset_of!(ProgramData, uniforms) == 0 && offset_of!(ProgramData, spill_size) == 24);
    assert!(offset_of!(ProgramData, threads) == 45 && offset_of!(ProgramData, single_seg) == 46);
    assert!(offset_of!(ProgramData, has_control_barrier) == 48);
    assert!(offset_of!(ProgramData, tmu_spills) == 28 && offset_of!(ProgramData, tmu_fills) == 32);
    assert!(offset_of!(ProgramData, compile_strategy_idx) == 44);
    assert!(size_of::<VertexData>() == 344 && align_of::<VertexData>() == 8);
    assert!(offset_of!(VertexData, base) == 0 && offset_of!(VertexData, uses_iid) == 56);
    assert!(offset_of!(VertexData, uses_biid) == 57 && offset_of!(VertexData, uses_vid) == 58);
    assert!(offset_of!(VertexData, vattr_sizes) == 59 && offset_of!(VertexData, writes_psiz) == 86);
    assert!(offset_of!(VertexData, vpm_input_size) == 76);
    assert!(offset_of!(VertexData, vpm_output_size) == 80);
    assert!(size_of::<GeometryData>() == 152 && align_of::<GeometryData>() == 8);
    assert!(offset_of!(GeometryData, base) == 0 && offset_of!(GeometryData, uses_pid) == 56);
    assert!(
        offset_of!(GeometryData, num_inputs) == 73 && offset_of!(GeometryData, input_slots) == 74
    );
    assert!(offset_of!(GeometryData, num_invocations) == 146);
    assert!(offset_of!(GeometryData, writes_psiz) == 147);
    assert!(size_of::<FragmentData>() == 168 && align_of::<FragmentData>() == 8);
    assert!(offset_of!(FragmentData, base) == 0 && offset_of!(FragmentData, uses_pid) == 56);
    assert!(offset_of!(FragmentData, input_slots) == 57 && offset_of!(FragmentData, flat) == 124);
    assert!(
        offset_of!(FragmentData, noperspective) == 136 && offset_of!(FragmentData, centroid) == 148
    );
    assert!(
        offset_of!(FragmentData, num_inputs) == 160 && offset_of!(FragmentData, writes_z) == 161
    );
    assert!(offset_of!(FragmentData, writes_z_from_fep) == 162);
    assert!(
        offset_of!(FragmentData, disable_ez) == 163
            && offset_of!(FragmentData, uses_center_w) == 164
    );
    assert!(offset_of!(FragmentData, implicit_varyings) == 165);
    assert!(
        offset_of!(FragmentData, wait_first) == 166
            && offset_of!(FragmentData, force_per_sample_msaa) == 167
    );
    assert!(size_of::<ComputeData>() == 72 && align_of::<ComputeData>() == 8);
    assert!(offset_of!(ComputeData, base) == 0 && offset_of!(ComputeData, shared_size) == 56);
    assert!(
        offset_of!(ComputeData, local_size) == 60
            && offset_of!(ComputeData, can_use_supergroups) == 66
    );
};

#[repr(C)]
pub(crate) struct Device {
    pub devinfo: *mut DeviceInfo,
    pub compiler: *const c_void,
    pub ops: *const BackendOps,
    pub backend: *mut c_void,
    pub has_draw_index_record: bool,
    pub shader_cache: *mut c_void,
    pub csd_unif_bo: *mut Buffer,
    pub csd_shared_bo: *mut Buffer,
}

// Match the assertions in native/mfv3d_shader_abi.c.
const _: () = {
    assert!(size_of::<SubmitCl>() == 568 && align_of::<SubmitCl>() == 8);
    assert!(size_of::<SubmitCsd>() == 312 && align_of::<SubmitCsd>() == 8);
    assert!(size_of::<BackendOps>() == 72 && align_of::<BackendOps>() == 8);
    assert!(offset_of!(BackendOps, bo_alloc) == 0);
    assert!(offset_of!(BackendOps, bo_alloc_ex) == 8);
    assert!(offset_of!(BackendOps, bo_free) == 16);
    assert!(offset_of!(BackendOps, bo_sync) == 24);
    assert!(offset_of!(BackendOps, submit_cl) == 32);
    assert!(offset_of!(BackendOps, submit_tfu) == 40);
    assert!(offset_of!(BackendOps, submit_csd) == 48);
    assert!(offset_of!(BackendOps, wait_idle) == 56);
    assert!(offset_of!(BackendOps, get_param) == 64);
    assert!(size_of::<Device>() == 64 && align_of::<Device>() == 8);
    assert!(offset_of!(Device, devinfo) == 0);
    assert!(offset_of!(Device, compiler) == 8);
    assert!(offset_of!(Device, ops) == 16);
    assert!(offset_of!(Device, backend) == 24);
    assert!(offset_of!(Device, has_draw_index_record) == 32);
    assert!(offset_of!(Device, shader_cache) == 40);
    assert!(offset_of!(Device, csd_unif_bo) == 48);
    assert!(offset_of!(Device, csd_shared_bo) == 56);
};
