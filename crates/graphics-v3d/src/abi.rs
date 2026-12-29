//! Shared LP64 records from graphics/v3d/mfv3d.h.
//!
//! Tables may supply only the callbacks used by a particular operation.
//! Keep every function pointer nullable, including the legacy allocator.
#![forbid(unsafe_code)]

use core::ffi::{c_char, c_void};
use core::mem::{align_of, offset_of, size_of};

pub(crate) const MAX_JOB_BOS: usize = 64;

#[repr(C)]
pub(crate) struct Buffer {
    pub handle: u32,
    pub offset: u32,
    pub size: u32,
    pub map: *mut c_void,
    pub no_sync: bool,
    pub no_post_sync: bool,
    pub client_mapped: bool,
    pub shared_read: bool,
    pub binning: bool,
    pub upload_bytes: u32,
    pub name: [u8; 32],
    pub surface_id: u32,
}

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
pub(crate) struct SubmitTfu {
    pub icfg: u32,
    pub iia: u32,
    pub iis: u32,
    pub ica: u32,
    pub iua: u32,
    pub ioa: u32,
    pub ios: u32,
    pub coef: [u32; 4],
    pub v71_ioc: u32,
    pub bo_handles: [u32; 4],
    pub bo_pre_nosync_mask: u32,
    pub bo_post_nosync_mask: u32,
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

#[repr(C)]
pub(crate) struct BackendOps {
    pub bo_alloc:
        Option<unsafe extern "C" fn(*mut c_void, u32, *const c_char, *mut Buffer) -> bool>,
    pub bo_alloc_ex:
        Option<unsafe extern "C" fn(*mut c_void, u32, *const c_char, bool, *mut Buffer) -> bool>,
    pub bo_free: Option<unsafe extern "C" fn(*mut c_void, *mut Buffer)>,
    pub bo_sync: Option<unsafe extern "C" fn(*mut c_void, *const Buffer) -> bool>,
    pub submit_cl: Option<unsafe extern "C" fn(*mut c_void, *const SubmitCl) -> bool>,
    pub submit_tfu: Option<unsafe extern "C" fn(*mut c_void, *const SubmitTfu) -> bool>,
    pub submit_csd: Option<unsafe extern "C" fn(*mut c_void, *const SubmitCsd) -> bool>,
    pub wait_idle: Option<unsafe extern "C" fn(*mut c_void) -> bool>,
    pub get_param: Option<unsafe extern "C" fn(*mut c_void, u32, *mut u64) -> bool>,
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

#[repr(C)]
pub(crate) struct Device {
    pub devinfo: *mut c_void,
    pub compiler: *const c_void,
    pub ops: *const BackendOps,
    pub backend: *mut c_void,
    pub has_draw_index_record: bool,
    pub shader_cache: *mut c_void,
    pub csd_unif_bo: *mut Buffer,
    pub csd_shared_bo: *mut Buffer,
}

// Match the assertions in tests/graphics/{offline,device}_parity.c.
const _: () = {
    assert!(size_of::<Buffer>() == 72 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, handle) == 0);
    assert!(offset_of!(Buffer, offset) == 4);
    assert!(offset_of!(Buffer, size) == 8);
    assert!(offset_of!(Buffer, map) == 16);
    assert!(offset_of!(Buffer, no_sync) == 24);
    assert!(offset_of!(Buffer, name) == 36);
    assert!(offset_of!(Buffer, surface_id) == 68);
    assert!(size_of::<SubmitCl>() == 568 && align_of::<SubmitCl>() == 8);
    assert!(size_of::<SubmitTfu>() == 72 && align_of::<SubmitTfu>() == 4);
    assert!(offset_of!(SubmitTfu, icfg) == 0 && offset_of!(SubmitTfu, iis) == 8);
    assert!(offset_of!(SubmitTfu, ios) == 24 && offset_of!(SubmitTfu, v71_ioc) == 44);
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
