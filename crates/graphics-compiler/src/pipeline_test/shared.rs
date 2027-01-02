//! Shared compiler and compositor jobs from test_shared_jobs.c at 4f584496.
//! A single client thread retains all images, the clip module and the ticket
//! until the final queue drain. The simulated kernel decodes each submission.
mod cases;

use super::{
    Buffer, Descriptor, File, Fixture, Pass, Read, create_buffer, diagnostic, mfrp_pass_begin,
    mfrp_pass_end, mfrp_pipeline_create,
};
use crate::pass_ffi::{FixtureInput, fixture_complete, fixture_draw};
use crate::shadow_ffi::Shadows;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{self, NonNull};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use pectin_graphics_compositor::compiler::{
    self,
    shared::{Image, Renderer},
};
use pectin_graphics_v3d::compiler::shared as queue;

type Ptr = *mut c_void;
const W: u32 = 1280;
const H: u32 = 720;

#[repr(C)]
struct Ticket {
    outstanding: AtomicU32,
    failed: AtomicU32,
    fault: AtomicU32,
}

static TICKET: Ticket = Ticket {
    outstanding: AtomicU32::new(0),
    failed: AtomicU32::new(0),
    fault: AtomicU32::new(0),
};

#[repr(C)]
struct Fields {
    shadows: Shadows,
    writes_memory: *mut bool,
    receipt: *const AtomicU64,
}

const _: () = {
    assert!(size_of::<Ticket>() == 12 && align_of::<Ticket>() == 4);
    assert!(size_of::<Fields>() == 40 && align_of::<Fields>() == 8);
};

// SAFETY: The private view is checked in compiler_abi.c. mfcs.h uses the
// process-lifetime ticket through atomic accesses. The program name is static.
unsafe extern "C" {
    fn setprogname(name: *const c_char);
    fn pectin_shared_fields(pass: Ptr) -> Fields;
    fn pectin_shared_count() -> u32;
    fn mfrp_pass_share(pass: Ptr, surface: *const c_void);
    fn mfrp_enqueue(pass: Ptr, ticket: *mut Ticket);
    fn mfrp_finish(ticket: *mut Ticket) -> c_int;
    fn mfrp_wait_resource(handle: u32);
}

pub(super) fn open() -> Option<Fixture> {
    // SAFETY: Set the same process identity before initializing either device.
    unsafe { setprogname(c"WindowServer".as_ptr()) };
    let mut bitcode = Vec::new();
    File::open("clip.bc")
        .ok()?
        .take(16384)
        .read_to_end(&mut bitcode)
        .ok()?;
    let mut fixture = Fixture::initialize(queue::backend())?;
    fixture.bitcode = bitcode;
    Some(fixture)
}

fn ticket() -> *mut Ticket {
    ptr::from_ref(&TICKET).cast_mut()
}

fn pending() -> u32 {
    // SAFETY: A single atomic load from the process-global queue.
    unsafe { pectin_shared_count() }
}

fn finish() -> bool {
    // SAFETY: The ticket stays live through the locked drain.
    unsafe { mfrp_finish(ticket()) != 0 }
}

fn wait_resource(image: &Image) {
    // SAFETY: The backing allocation lives until process exit.
    unsafe { mfrp_wait_resource(image.handle()) };
}

fn submit_before(dst: &Image, read: &Image) {
    // SAFETY: Both BOs outlive all work on the shared connection.
    unsafe { compiler::submit_before(dst.reference(), 64 * 64, &[read.reference()]) };
}

struct Work<'a> {
    fixture: &'a Fixture,
    renderer: Renderer,
    pipeline: NonNull<c_void>,
    at: usize,
}

#[derive(PartialEq)]
enum Mode {
    Share,
    Separate,
    Side,
}

struct OpenPass<'a> {
    raw: NonNull<c_void>,
    _target: &'a Image,
}

impl OpenPass<'_> {
    fn fields(&self) -> Fields {
        // SAFETY: The pass owns the private slots through end.
        unsafe { pectin_shared_fields(self.raw.as_ptr()) }
    }

    fn writes_memory(&self) {
        // SAFETY: This client exclusively owns the recording until end.
        unsafe { self.fields().writes_memory.write(true) };
    }

    fn end(self) {
        let mut error = [0; 256];
        let mut us = 0;
        // SAFETY: Transfer the open pass exactly once with disjoint outputs.
        let ok =
            unsafe { mfrp_pass_end(self.raw.as_ptr(), &mut us, error.as_mut_ptr(), error.len()) };
        assert_ne!(ok, 0, "{}", diagnostic(&error));
    }
}

impl Work<'_> {
    fn image(&self, name: &CStr, width: u32, height: u32) -> Image {
        let (handle, va, _) = self.fixture.buffer(width * height * 4, name);
        // SAFETY: The renderer retains the new 32-bit allocation for process life.
        unsafe { Image::new(handle, va, width, height) }
    }

    fn begin<'a>(&self, target: &'a Image, mode: Mode) -> OpenPass<'a> {
        static VERTICES: [[f32; 5]; 3] = [
            [0., 0., 0., 1., 0.],
            [1., 0., 0., 1., 0.],
            [0., 1., 0., 1., 0.],
        ];
        // SAFETY: Enter unlocked. All previously submitted BOs stay live.
        unsafe {
            match mode {
                Mode::Share => compiler::submit_others(target.surface()),
                Mode::Separate => compiler::submit(),
                Mode::Side => {} // Already ordered by submit_before.
            }
        }
        let (width, height) = target.size();
        let desc = Pass::shared_fixture(target.handle(), target.va(), width, height);
        let mut error = [0; 256];
        // SAFETY: The device is initialized and all attachment fields are live.
        let pass = unsafe { mfrp_pass_begin(&desc, error.as_mut_ptr(), error.len()) };
        let raw = NonNull::new(pass).unwrap_or_else(|| panic!("{}", diagnostic(&error)));
        let viewport = [0., 0., width.into(), height.into(), 0., 1.];
        let scissor = if width > 600 {
            [600, 300, 50, 50]
        } else {
            [0, 0, 50, 50]
        };
        // SAFETY: The pass borrows the target through end. The ticket, vertex
        // array and compiled clip pipeline remain valid across all submissions.
        let drawn = unsafe {
            if mode == Mode::Share {
                mfrp_pass_share(pass, target.surface());
            }
            mfrp_enqueue(pass, ticket());
            fixture_draw(
                pass,
                self.pipeline.as_ptr(),
                FixtureInput::Shared(&VERTICES, scissor),
                viewport,
                &mut error,
            )
        };
        assert!(drawn, "{}", diagnostic(&error));
        OpenPass {
            raw,
            _target: target,
        }
    }

    fn pass(&self, target: &Image) {
        self.begin(target, Mode::Share).end();
    }

    fn expect(&mut self, target: &Image, draws: u32) {
        let job = queue::stats(self.at);
        assert_eq!((job.store_addr[0], job.draws), (target.va(), draws));
        self.at += 1;
    }

    fn settled(&self) {
        assert_eq!(queue::count(), self.at);
        assert_eq!(pending(), 0);
        assert_eq!(TICKET.outstanding.load(Ordering::Relaxed), 0);
    }

    fn advance(&mut self, jobs: usize) {
        self.at += jobs;
        self.settled();
    }

    fn copy_buffer(&self, bytes: u32, name: &CStr) -> NonNull<Buffer> {
        // SAFETY: The live device gives us a fresh BO. Set its CPU sync flag
        // before publishing either texture to a pass.
        unsafe {
            let raw = create_buffer(self.fixture.device.as_ptr(), bytes, name, true);
            let mut buffer = NonNull::new(raw.cast::<Buffer>()).expect("copy buffer");
            buffer.as_mut().no_sync = true;
            buffer
        }
    }

    fn shadow_copy(&mut self, target: &Image) {
        let src = self.copy_buffer(256 * 64, c"texture");
        let dst = self.copy_buffer(65536, c"copy");
        let reader = self.begin(target, Mode::Share);
        let first = reader.fields();
        // SAFETY: Install a borrowed copy in the open pass before publication.
        unsafe { first.shadows.shared_copy(src, dst, false) };
        reader.end();
        queue::take_order();
        let writer = self.begin(target, Mode::Share);
        let second = writer.fields();
        let mut error = [0; 512];
        // SAFETY: Both BOs stay live. The reader is retained by its ticket
        // until finish. Copying submits the reader without retiring it. Remove
        // the borrowed slots before either pass can release the shared BOs.
        unsafe {
            second.shadows.shared_copy(src, dst, true);
            assert!(
                fixture_complete(writer.raw.as_ptr(), Some(&mut error)),
                "{}",
                diagnostic(&error)
            );
            assert_eq!(queue::take_order(), b"RT");
            assert_ne!((*first.receipt).load(Ordering::Acquire), 0);
            first.shadows.clear_shared();
            second.shadows.clear_shared();
        }
        writer.end();
        assert!(finish());
        self.advance(2);
    }
}

pub(super) fn run(fixture: &Fixture) -> bool {
    // SAFETY: This is the only entry for these two global devices. The
    // compiler owns its device through the final compositor flush.
    let renderer = unsafe {
        queue::bind(fixture.device.as_ptr());
        Renderer::install()
    };
    let mut desc =
        Descriptor::target_fixture(&fixture.bitcode, c"clip_vertex", c"clip_fragment", 80, None);
    desc.state.vertex_fixture(20, [31, 13], 16);
    let mut error = [0; 512];
    // SAFETY: Both clip modules and names live through final completion.
    let raw = unsafe { mfrp_pipeline_create(&desc, error.as_mut_ptr(), error.len()) };
    let pipeline = NonNull::new(raw).unwrap_or_else(|| panic!("{}", diagnostic(&error)));
    let mut work = Work {
        fixture,
        renderer,
        pipeline,
        at: 0,
    };
    work.cases();
    println!(
        "PASS shared jobs: order, waits, small images on the side, pictures of another thread, repeated pictures, full jobs, display copy, texture copies and failures ({} jobs)",
        queue::count()
    );
    true
}
