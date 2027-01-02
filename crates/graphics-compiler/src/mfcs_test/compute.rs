//! Synchronous AIR pipeline creation and dispatch for the capture workloads.
use super::{Error, Ptr, Run, device::Buffer, message};
use crate::compiler_ffi::{Bindings, Pipeline};
use crate::pass_ffi::Buffer as Binding;
use crate::render::Constants;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::mem::offset_of;
use core::ptr::{NonNull, null};
use pectin_graphics_air::compiler::Info;

type Dimensions = [u32; 3];

#[repr(C)]
pub(super) struct Linked {
    pub(super) name: *const c_char,
    pub(super) bitcode: *const u8,
    pub(super) size: usize,
}

// compiler_abi.c checks the same descriptor against mf_air_linked_function.
const _: () = {
    assert!(size_of::<Linked>() == 24 && align_of::<Linked>() == 8);
    assert!(
        offset_of!(Linked, name) == 0
            && offset_of!(Linked, bitcode) == 8
            && offset_of!(Linked, size) == 16
    );
};

// SAFETY: The compiler borrows the supplied bitcode and descriptors only
// during each call. A successful create transfers one owned pipeline.
unsafe extern "C" {
    fn mfcs_pipeline_create(
        bitcode: *const u8,
        size: usize,
        name: *const c_char,
        constants: *const c_void,
        error: *mut u8,
        capacity: usize,
    ) -> Ptr;
    fn mfcs_pipeline_create_raw(
        bitcode: *const u8,
        size: usize,
        name: *const c_char,
        mask: &[u64; 2],
        rows: &[[core::mem::MaybeUninit<u8>; 16]; 128],
        error: *mut u8,
        capacity: usize,
    ) -> Ptr;
    fn mfcs_pipeline_create_linked(
        bitcode: *const u8,
        size: usize,
        name: *const c_char,
        constants: *const c_void,
        linked: *const Linked,
        count: u32,
        error: *mut u8,
        capacity: usize,
    ) -> Ptr;
    fn mfcs_pipeline_set_exact_sampling(pipeline: Ptr, mask: u32);
    fn mfcs_pipeline_destroy(pipeline: Ptr);
    fn mfcs_pipeline_static_shared(pipeline: Ptr) -> u32;
    fn mfcs_dispatch(
        pipeline: Ptr,
        bindings: &Bindings,
        groups: &Dimensions,
        local: &Dimensions,
        grid: *const Dimensions,
        error: *mut u8,
        capacity: usize,
    ) -> c_int;
}

pub(super) struct Compute(NonNull<c_void>);

impl Compute {
    fn metadata(&self) -> &Pipeline {
        // SAFETY: The native allocation begins with the checked immutable
        // pipeline prefix. The handle stays live until the owner is dropped.
        unsafe { self.0.cast::<Pipeline>().as_ref() }
    }

    pub(super) fn info(&self) -> &Info {
        &self.metadata().info
    }

    pub(super) fn max_threads(&self) -> u32 {
        self.metadata().max_threads()
    }

    pub(super) fn static_shared(&self) -> u32 {
        // SAFETY: The pipeline owns its live Mesa shader template.
        unsafe { mfcs_pipeline_static_shared(self.0.as_ptr()) }
    }

    pub(super) fn set_exact(pipeline: Option<&Self>, mask: u32) {
        let ptr = pipeline.map_or(core::ptr::null_mut(), |p| p.0.as_ptr());
        // SAFETY: The adapter accepts null. This pipeline is exclusively
        // held by the fixture and has not dispatched any jobs yet.
        unsafe { mfcs_pipeline_set_exact_sampling(ptr, mask) };
    }

    pub(super) fn create(name: &CStr, code: &[u8], error: &mut Error) -> Option<Self> {
        Self::specialize(name, code, None, error)
    }

    pub(super) fn specialize(
        name: &CStr,
        code: &[u8],
        constants: Option<&Constants>,
        error: &mut Error,
    ) -> Option<Self> {
        // SAFETY: The optional packed constants, module, name and
        // disjoint diagnostic buffer all outlive pipeline creation.
        let handle = unsafe {
            mfcs_pipeline_create(
                code.as_ptr(),
                code.len(),
                name.as_ptr(),
                constants.map_or(null(), |c| core::ptr::from_ref(c).cast()),
                error.as_mut_ptr(),
                error.len(),
            )
        };
        NonNull::new(handle).map(Self)
    }

    pub(super) fn raw_constants(
        name: &CStr,
        code: &[u8],
        constants: &Constants,
        error: &mut Error,
    ) -> Option<Self> {
        let (mask, rows) = constants.raw();
        // SAFETY: The resolver initialized each selected sixteen-byte row.
        // The captured module and tables stay live through AIR translation.
        let handle = unsafe {
            mfcs_pipeline_create_raw(
                code.as_ptr(),
                code.len(),
                name.as_ptr(),
                mask,
                rows,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        NonNull::new(handle).map(Self)
    }

    pub(super) fn make(run: &mut Run, (name, code): (&CStr, &[u8])) -> Option<Self> {
        let mut error = [0; 512];
        let pipeline = Self::create(name, code, &mut error);
        check!(
            run,
            pipeline.is_some(),
            "{}: {}",
            name.to_string_lossy(),
            message(&error)
        );
        pipeline
    }

    pub(super) fn linked(
        name: &CStr,
        code: &[u8],
        functions: [(&CStr, &[u8]); 2],
        error: &mut Error,
    ) -> Option<Self> {
        let linked = functions.map(|(name, code)| Linked {
            name: name.as_ptr(),
            bitcode: code.as_ptr(),
            size: code.len(),
        });
        // SAFETY: The module, two function records, their names and AIR
        // remain live through the synchronous linked translation.
        let handle = unsafe {
            mfcs_pipeline_create_linked(
                code.as_ptr(),
                code.len(),
                name.as_ptr(),
                null(),
                linked.as_ptr(),
                linked.len() as u32,
                error.as_mut_ptr(),
                error.len(),
            )
        };
        NonNull::new(handle).map(Self)
    }

    /// # Safety
    /// Supply the complete live bindings required by dispatch.
    pub(super) unsafe fn run(
        &self,
        run: &mut Run,
        name: &str,
        bindings: &Bindings,
        [gx, gy]: [u32; 2],
        [tx, ty]: [u32; 2],
        grid: Option<Dimensions>,
    ) -> bool {
        let mut error = [0; 512];
        // SAFETY: This forwards the caller's live bindings unchanged.
        let ok = unsafe { self.dispatch(bindings, [gx, gy, 1], [tx, ty, 1], grid, &mut error) };
        check!(run, ok, "{name}: {}", message(&error));
        ok
    }

    /// # Safety
    /// Supply the live bindings required by dispatch. For dispatchThreads
    /// the captured dimensions are the exact grid and local sizes are nonzero.
    pub(super) unsafe fn capture(
        &self,
        bindings: &Bindings,
        grid: Dimensions,
        local: Dimensions,
        threads: bool,
        error: &mut Error,
    ) -> bool {
        let groups = if threads {
            core::array::from_fn(|i| grid[i].wrapping_add(local[i]).wrapping_sub(1) / local[i])
        } else {
            grid
        };
        // SAFETY: The caller retains every input through dispatch.
        unsafe { self.dispatch(bindings, groups, local, threads.then_some(grid), error) }
    }

    /// # Safety
    /// Keep all referenced BOs and upload bytes stationary and live
    /// until this synchronous dispatch returns. Exclude CPU map users.
    pub(super) unsafe fn dispatch(
        &self,
        bindings: &Bindings,
        groups: Dimensions,
        local: Dimensions,
        grid: Option<Dimensions>,
        error: &mut [u8],
    ) -> bool {
        // SAFETY: The caller retains the complete bindings. All dimensions
        // and error bytes live in disjoint storage for this call.
        unsafe {
            mfcs_dispatch(
                self.0.as_ptr(),
                bindings,
                &groups,
                &local,
                grid.as_ref().map_or(null(), core::ptr::from_ref),
                error.as_mut_ptr(),
                error.len(),
            ) != 0
        }
    }
}

impl Drop for Compute {
    fn drop(&mut self) {
        // SAFETY: Every dispatch has returned and this owner is unique.
        unsafe { mfcs_pipeline_destroy(self.0.as_ptr()) }
    }
}

impl Buffer {
    pub(super) fn binding(&self, offset: u32, size: u32) -> Binding {
        let (handle, va) = self.address();
        let mut binding = Binding::binding((handle, va, size));
        binding.offset = offset;
        binding
    }
}
