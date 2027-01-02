//! Private Metal pass state, the compiler's own split operations and
//! Mesa's V3D 7.1 unpackers for the offline depth/stencil workload.

use super::finish;
use crate::pass::creation::{Descriptor, depth_stencil};
use crate::pass::targets::Aspect;
use crate::pass::{Formats, Texture, V3d};
use core::ffi::{CStr, c_int, c_void};
use core::marker::PhantomData;
use core::mem::MaybeUninit;
use core::ptr::{self, NonNull};
use pectin_graphics_layout::binding::Texture as TextureBinding;
use pectin_graphics_layout::transfer::Buffer;
use pectin_graphics_v3d::compiler::OfflineDevice;

type Ptr = *mut c_void;
type Error = [u8; 256];

#[repr(C, align(8))]
struct Completion([MaybeUninit<u8>; 632]);

#[repr(C)]
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Transfer {
    pub buffer: u32,
    pub format: u32,
    pub address: u32,
    pub memory: u32,
    pub stride: u32,
    pub decimate: u32,
}

const _: () = {
    assert!(size_of::<Transfer>() == 24 && align_of::<Transfer>() == 4);
    assert!(size_of::<Completion>() == 632 && align_of::<Completion>() == 8);
};

// SAFETY: compiler_abi.c lends its actual global device, initializes the
// completion frame and checks the packet sizes against the Mesa headers.
// mfcs.h declares the pass lifetime and tiled row operations.
unsafe extern "C" {
    fn pectin_fixture_device() -> Ptr;
    fn pectin_depth_ready() -> Ptr;
    fn pectin_depth_state(
        pass: Ptr,
        scratch: &mut *mut Buffer,
        list: &mut *const u8,
        capacity: &mut u32,
        format: &mut u32,
    ) -> *const [Aspect; 2];
    fn pectin_depth_split(
        job: *mut Completion,
        pass: Ptr,
        error: &mut Error,
        size: usize,
        prepare: &mut bool,
    ) -> *const finish::Ops;
    fn pectin_depth_unpack(bytes: *const u8, store: bool) -> Transfer;
    fn mfrp_pass_begin(desc: &Descriptor, error: &mut Error, capacity: usize) -> Ptr;
    fn mfrp_pass_set_zs_store(pass: Ptr, stencil: u8, store: u8) -> c_int;
    fn mfrp_pass_end(pass: Ptr, gpu_us: *mut u64, error: &mut Error, capacity: usize) -> c_int;
    fn mfrp_s8_move(
        image: *mut u8,
        width: u32,
        height: u32,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        rows: *mut u8,
        pitch: u32,
        load: c_int,
    );
}

pub(crate) fn bind_depth(view: &mut Texture) {
    // SAFETY: pass.rs and graphics-layout's binding.rs check every field
    // against mfcs_texture. Both views permit every integer bit pattern.
    let binding = unsafe { &mut *ptr::from_mut(view).cast::<TextureBinding>() };
    binding.bind_depth();
}

pub(crate) fn move_rows(
    image: &mut [u8],
    dimensions: [u32; 2],
    region: [u32; 4],
    rows: &mut [u8],
    pitch: u32,
    load: bool,
) {
    let [width, height] = dimensions;
    let [x, y, w, h] = region;
    assert!(w <= width && h <= height && x <= width - w && y <= height - h);
    assert!(pitch >= w && rows.len() >= pitch as usize * h as usize);
    assert!(image.len() >= V3d.stencil_pitch(width, height, false) as usize * height as usize);
    // SAFETY: The non-overlapping buffers cover every selected sample
    // and its padded UIF allocation. Neither mapping escapes this call.
    unsafe {
        mfrp_s8_move(
            image.as_mut_ptr(),
            width,
            height,
            x,
            y,
            w,
            h,
            rows.as_mut_ptr(),
            pitch,
            load.into(),
        )
    }
}

pub(crate) struct Fixture<'a> {
    device: &'a OfflineDevice,
    log: Ptr,
    error: Error,
}

pub(crate) struct Pass<'a, 'd> {
    fixture: &'a mut Fixture<'d>,
    raw: NonNull<c_void>,
}

pub(crate) struct State {
    pub aspects: [Aspect; 2],
    pub scratch: *mut Buffer,
    pub format: u32,
    list: *const u8,
    capacity: u32,
}

impl<'d> Fixture<'d> {
    fn diagnostic(&self) -> &CStr {
        CStr::from_bytes_until_nul(&self.error).expect("unterminated render diagnostic")
    }

    pub(crate) fn begin(&mut self, desc: &Descriptor) -> Pass<'_, 'd> {
        // SAFETY: The fixture owns the attachment allocation through
        // completion and lends disjoint diagnostic storage.
        let raw = unsafe { mfrp_pass_begin(desc, &mut self.error, 256) };
        let raw = NonNull::new(raw).unwrap_or_else(|| panic!("begin: {:?}", self.diagnostic()));
        Pass { fixture: self, raw }
    }

    pub(crate) fn reject(&mut self, desc: &Descriptor) {
        // SAFETY: The same genuine backing allocation is live even for
        // the deliberately invalid pitch, offset and stride descriptors.
        let raw = unsafe { mfrp_pass_begin(desc, &mut self.error, 256) };
        assert!(raw.is_null(), "unexpected pass: {:?}", self.diagnostic());
    }
}

impl<'a> Pass<'a, '_> {
    pub(crate) fn state(&self) -> State {
        let (mut scratch, mut list) = (ptr::null_mut(), ptr::null());
        let (mut capacity, mut format) = (0, 0);
        // SAFETY: Read both initialized attachments while this pass is
        // stationary. Copy the values before allowing a split or finish.
        let aspects = unsafe {
            *pectin_depth_state(
                self.raw.as_ptr(),
                &mut scratch,
                &mut list,
                &mut capacity,
                &mut format,
            )
        };
        State {
            aspects,
            scratch,
            format,
            list,
            capacity,
        }
    }

    pub(crate) fn stores(&mut self, mask: u8) {
        for i in 0..2 {
            // SAFETY: Only the live job and plan are updated. Supply the
            // original unnormalized stencil mask (0 or 2).
            let ok = unsafe { mfrp_pass_set_zs_store(self.raw.as_ptr(), i, mask & (1 << i)) };
            assert_ne!(ok, 0, "set store: {:?}", self.fixture.diagnostic());
        }
    }

    pub(crate) fn split(&mut self) {
        let mut job = MaybeUninit::<Completion>::uninit();
        let mut prepare = false;
        // SAFETY: The sole thread has exclusive compiler access. Native
        // storage and callbacks stay live through completion and restart.
        let ok = unsafe {
            let ops = pectin_depth_split(
                job.as_mut_ptr(),
                self.raw.as_ptr(),
                &mut self.fixture.error,
                256,
                &mut prepare,
            );
            finish::Native::new(job.as_mut_ptr().cast(), &*ops).split(prepare)
        };
        assert!(ok, "split: {:?}", self.fixture.diagnostic());
    }

    pub(crate) fn finish(self, validate: bool) -> Packets<'a> {
        let state = self.state();
        // SAFETY: This consumes the sole live pass and declines timing data.
        let ok = unsafe {
            mfrp_pass_end(
                self.raw.as_ptr(),
                ptr::null_mut(),
                &mut self.fixture.error,
                256,
            )
        };
        assert_ne!(ok, 0, "end: {:?}", self.fixture.diagnostic());
        if validate {
            // SAFETY: The device retains the finished job's command pool
            // and buffers. The original fixture sends diagnostics to stderr.
            let errors = unsafe { self.fixture.device.validate_last(self.fixture.log) };
            assert_eq!(errors, 0, "validate: {:?}", self.fixture.diagnostic());
        }
        Packets {
            cursor: state.list,
            remaining: state.capacity,
            owner: PhantomData,
        }
    }
}

// The pool keeps the indirect mapping live after the pass ends. Borrow
// the fixture exclusively until the last packet read to prevent slot reuse.
pub(crate) struct Packets<'a> {
    cursor: *const u8,
    remaining: u32,
    owner: PhantomData<&'a mut ()>,
}

impl Packets<'_> {
    pub(crate) fn skip(&mut self, bytes: u32) {
        assert!(bytes <= self.remaining);
        self.cursor = self.cursor.wrapping_add(bytes as usize);
        self.remaining -= bytes;
    }

    pub(crate) fn opcode(&self) -> u8 {
        assert!(self.remaining > 0);
        // SAFETY: This test reads the prefix initialized by pass completion.
        unsafe { self.cursor.read() }
    }

    pub(crate) fn transfer(&mut self, store: bool) -> Transfer {
        let bytes = self.cursor;
        assert_eq!(self.opcode(), if store { 29 } else { 30 });
        self.skip(13);
        // SAFETY: The matching Mesa unpacker reads one 13-byte packet.
        unsafe { pectin_depth_unpack(bytes, store) }
    }
}

// SAFETY: Sole native entry point in the dedicated offline workload.
#[unsafe(export_name = "main")]
extern "C" fn run() -> c_int {
    depth_stencil::rows();
    // SAFETY: This process owns the unused global device. Publish readiness
    // only after the real offline backend has initialized it.
    let device = unsafe { OfflineDevice::open(pectin_fixture_device()) }.expect("offline device");
    // SAFETY: The adapter returns the process's live stderr.
    let log = unsafe { pectin_depth_ready() };
    let bo = device
        .buffer(4 * 1024 * 1024, c"depth/stencil")
        .expect("depth/stencil allocation");
    let mut fixture = Fixture {
        device: &device,
        log,
        error: [0; 256],
    };
    depth_stencil::passes(&mut fixture, bo.binding());
    drop(bo);
    drop(device);
    println!("PASS independent depth and stencil transfers, samples, split and late stores");
    0
}
