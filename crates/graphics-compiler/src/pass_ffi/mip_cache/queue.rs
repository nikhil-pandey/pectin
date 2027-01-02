//! Real render submission and retirement. Only the six IOKit queue
//! operations are scripted, using the compiler's actual in-flight count.
use super::{Fixture, Pass, Ptr, RGBA8_UNORM, Surface, Texture, mip, pending::Output};
use crate::pass_ffi::Buffer;
use crate::resources::{Access, Client};
use core::cell::Cell;
use core::ffi::c_int;
use core::ptr;
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use pectin_graphics_layout::image::format::BGRA8_UNORM;
use pectin_graphics_layout::transfer::{Buffer as Bo, raster_surface};

#[repr(C)]
#[derive(Default)]
struct Ticket {
    outstanding: AtomicU32,
    failed: AtomicU32,
    fault: AtomicU32,
}

#[repr(C)]
struct Bounds([i32; 4]);

const _: () = {
    assert!(size_of::<Ticket>() == 12 && align_of::<Ticket>() == 4);
    assert!(size_of::<Bounds>() == 16 && align_of::<Bounds>() == 4);
};

// SAFETY: mfcs.h owns these entry points. Each ticket has the native
// three-word layout and its fields support atomic updates through retirement.
unsafe extern "C" {
    fn pectin_mip_target(pass: Ptr, surface: Surface, bounds: Bounds);
    fn mfrp_track_output(pass: Ptr, output: Output);
    fn mfrp_enqueue(pass: Ptr, ticket: &Ticket);
    fn mfrp_finish(ticket: &Ticket) -> c_int;
    safe fn mfrp_wait_resource(handle: u32);
    safe fn mfrp_wait_writes(handle: u32, va: u32);
    safe fn mfrp_wait_surface(handle: u32, sid: u32);
    safe fn mfrp_desktop_barrier();
}

impl Ticket {
    fn count(&self) -> u32 {
        self.outstanding.load(SeqCst)
    }

    fn finish(&self) -> bool {
        // SAFETY: All retained passes for this ticket have been published.
        // It remains stationary until the synchronous drain returns.
        unsafe { mfrp_finish(self) != 0 }
    }
}

#[derive(Clone, Copy, Default)]
struct Marks {
    by_surface: [u32; 8],
    invalid: u32,
}

std::thread_local! {
    static MARKS: Cell<Marks> = Cell::new(Marks::default());
}

pub(in crate::pass_ffi) fn mark(sid: u32, width: u32, height: u32, bounds: [u32; 4]) {
    assert!((1..8).contains(&sid));
    assert_eq!((width, height), (64, 32));
    let mut marks = MARKS.get();
    if bounds[2] == 0 && bounds[3] == 0 {
        marks.invalid += 1;
    } else {
        assert_eq!(bounds, [3, 4, 31, 17]);
    }
    marks.by_surface[sid as usize] += 1;
    MARKS.set(marks);
}

fn marks(sid: usize) -> u32 {
    MARKS.get().by_surface[sid]
}

impl Pass {
    fn wrap(&self, client: Client) -> *mut Bo {
        // SAFETY: The recording owns the wrapper list exclusively. Even
        // manually queued readers are stationary until a wait below.
        let buffer = unsafe { self.wrappers.wrap(client) };
        assert!(!buffer.is_null());
        buffer
    }

    fn buffer(&self, binding: &Buffer, read_only: bool) {
        // SAFETY: The binding is initialized and its fields are copied
        // into this pass's exclusive list before return.
        let bo = unsafe { self.wrappers.buffer(binding, read_only) };
        assert!(!bo.is_null());
    }

    fn desktop(ticket: &Ticket, handle: u32, sid: u32) -> Self {
        let pass = Self::new();
        let bo = pass.wrap(Client::new(handle, handle * 16384, 8192, true, true, false));
        pass.shape(64, 32);
        let surface = raster_surface(bo, 0, 64, 32, 256, BGRA8_UNORM);
        // SAFETY: The pass owns this BO and has one color slot. The output
        // is static and the calling scope retains its ticket through finish.
        unsafe {
            pectin_mip_target(pass.raw, surface, Bounds([3, 4, 31, 17]));
            mfrp_track_output(pass.raw, Output::scripted(sid, handle));
            mfrp_enqueue(pass.raw, ticket);
        }
        pass
    }

    fn submit(self) {
        assert!(self.complete(None));
    }
}

impl Fixture<'_> {
    fn connect(&self, queued: bool) {
        // SAFETY: Only this thread accesses the compiler's client slot.
        unsafe {
            *self.globals.used = self.globals.client;
            *self.globals.queued = queued;
        }
    }

    fn disconnect(&self) {
        // SAFETY: The fixture has finished all tickets on this connection.
        unsafe {
            *self.globals.queued = false;
            *self.globals.used = ptr::null_mut();
        }
    }

    fn count(&self) -> u32 {
        self.globals.count.load(SeqCst)
    }

    fn pending_renders(&self) -> u32 {
        // SAFETY: This aligned process-lifetime counter is updated atomically.
        unsafe { (*self.globals.pending).load(SeqCst) }
    }

    fn publish(&self, pass: &Pass, ticket: &Ticket, receipt: u64) {
        let index = self.count();
        assert!(index < 15); // RP_MAX_POOLS - 1
        // SAFETY: Publish exactly one initialized pass into the next free
        // slot. Its allocation and ticket survive until the matching wait.
        unsafe {
            mfrp_enqueue(pass.raw, ticket);
            ticket.outstanding.fetch_add(1, SeqCst);
            *pass.receipt = receipt;
            *self.globals.waiting.add(index as usize) = pass.raw;
            self.globals.count.fetch_add(1, SeqCst);
            (*self.globals.pending).fetch_add(1, SeqCst);
        }
    }

    pub(super) fn dependencies(&self) {
        let tickets = [Ticket::default(), Ticket::default()];
        self.connect(false);
        for n in 0..3 {
            let pass = Pass::new();
            pass.wrap(Client::new(10 + n, 0, 256, false, false, false));
            self.publish(&pass, &tickets[usize::from(n == 2)], u64::from(n + 1));
        }
        mfrp_wait_resource(99);
        assert_eq!((mip::state().completed, self.count()), (0, 3));
        mfrp_wait_resource(11);
        assert_eq!(
            (mip::state().completed, self.count(), self.pending_renders()),
            (2, 1, 1)
        );
        assert!(tickets[0].finish());
        assert_eq!(mip::state().completed, 2);
        assert!(!tickets[1].finish());
        assert_eq!(mip::state().completed, 3);
        assert_eq!(
            (tickets[1].count(), self.count(), self.pending_renders()),
            (0, 0, 0)
        );
        self.disconnect();
    }

    fn reader(&self, ticket: &Ticket, owned: bool) -> Pass {
        let pass = Pass::new();
        assert!(self.count() < 15);
        pass.buffer(
            &Buffer {
                handle: 22,
                va: 4096,
                owned_bo: u8::from(owned),
                ..Buffer::default()
            },
            true,
        );
        self.publish(
            &pass,
            ticket,
            mip::state().completed + u64::from(self.count()) + 1,
        );
        pass
    }

    pub(super) fn readers(&self) {
        let ticket = Ticket::default();
        self.connect(false);
        let wait = |offset, shared_read| {
            self.pending().wait(Access {
                handle: 22,
                offset,
                surface_id: 0,
                shared_read,
            })
        };
        for i in 0..3 {
            wait(4096, true);
            assert_eq!(self.count(), i);
            self.reader(&ticket, true);
        }
        wait(4096, true);
        assert_eq!(ticket.count(), 3);
        wait(4096, false); // overwrite waits for every reader
        assert_eq!(ticket.count(), 0);

        let pass = self.reader(&ticket, true);
        let dst = pass.wrap(Client::new(22, 4096, 256, true, true, false));
        // SAFETY: No wait has retired this reader or its BO.
        assert!(!unsafe { (*dst).shared_read });
        assert_eq!(pass.wrap(Client::new(22, 4096, 256, true, true, true)), dst);
        // SAFETY: Rebinding preserves the original allocation.
        assert!(!unsafe { (*dst).shared_read });
        wait(4096, true); // the write wins in either binding order
        assert_eq!(self.count(), 0);
        self.reader(&ticket, false); // unknown backing or import
        wait(4096, true);
        assert_eq!(self.count(), 0);
        self.reader(&ticket, true);
        wait(8192, true); // a different base in the same allocation
        assert_eq!(self.count(), 0);
        let pass = self.reader(&ticket, true);
        pass.wrap(Client::new(22, 8192, 256, false, false, false));
        wait(4096, true); // the first match cannot hide a later alias
        assert_eq!(self.count(), 0);
        self.reader(&ticket, true);
        mfrp_wait_resource(22); // CPU access stays exclusive
        assert!(ticket.finish());
        assert_eq!(
            (ticket.count(), self.count(), self.pending_renders()),
            (0, 0, 0)
        );
        self.disconnect();
    }

    pub(super) fn desktop(&self) {
        let ticket = Ticket::default();
        self.connect(true);
        let start = mip::state().completed;
        let first = Pass::desktop(&ticket, 21, 1);
        assert!(first.complete(None));
        // SAFETY: Both fields belong to the newly queued, unretired pass.
        assert!(unsafe { *first.receipt != 0 && *first.post });
        Pass::desktop(&ticket, 22, 2).submit();
        assert_eq!(
            (mip::state().completed, ticket.count(), marks(1), marks(2)),
            (start, 2, 1, 1)
        );
        // Different import of the first surface. Leave the second pending.
        self.pending().wait(Access {
            handle: 31,
            offset: 0,
            surface_id: 1,
            shared_read: false,
        });
        assert_eq!(
            (mip::state().completed, marks(1), marks(2)),
            (start + 1, 2, 1)
        );
        let next = Pass::desktop(&ticket, 32, 2);
        next.buffer(
            &Buffer {
                handle: 40,
                surface_id: 3,
                ..Buffer::default()
            },
            true,
        );
        next.submit();
        let state = mip::state();
        assert_eq!(
            (state.completed, marks(2), ticket.count(), state.last_write),
            (start + 1, 2, 2, 40)
        );
        assert_eq!(state.waited_handle, 40);
        Pass::desktop(&ticket, 41, 3).submit();
        assert_eq!((marks(2), ticket.count()), (2, 3));
        mfrp_wait_resource(32);
        assert_eq!((marks(2), ticket.count()), (4, 1));
        mip::update(|s| s.failed_receipt = s.completed + 1);
        mfrp_desktop_barrier();
        assert_eq!((marks(3), MARKS.get().invalid), (2, 1));
        assert!(!ticket.finish());
        assert_eq!(
            (ticket.count(), self.count(), self.pending_renders()),
            (0, 0, 0)
        );
        mip::update(|s| s.reject_submit = true);
        let bad = Pass::desktop(&ticket, 42, 4);
        assert!(!bad.complete(None));
        // SAFETY: Rejection leaves ownership with this recording.
        assert_eq!(unsafe { *bad.receipt }, 0);
        assert_eq!((marks(4), MARKS.get().invalid), (2, 2));
        self.release(bad);
        mip::update(|s| s.reject_submit = false);
        self.disconnect();
    }

    fn queued_copies(&self, texture: &Texture, levels: u32) {
        for fail in [false, true] {
            let ticket = Ticket::default();
            Pass::desktop(&ticket, 50, 5).submit();
            let next = Pass::desktop(&ticket, 51, 6);
            let direct = self.device.tfu_count();
            let before = mip::state();
            let mut error = [0; 128];
            self.shadow(&next, texture, RGBA8_UNORM, &mut error);
            next.copy(&mut error);
            assert_eq!(self.device.tfu_count(), direct);
            assert_eq!(mip::state().queued_copies, before.queued_copies + levels);
            assert_eq!(ticket.count(), 1);
            next.submit();
            if levels == 1 {
                assert_eq!(ticket.count(), 2);
            }
            assert_eq!(mip::state().checked_copies, before.checked_copies);
            mip::update(|s| s.copy_fails = fail);
            mfrp_desktop_barrier();
            assert_eq!(mip::state().checked_copies, before.checked_copies + levels);
            assert_eq!(ticket.finish(), !fail);
        }
        mip::update(|s| s.copy_fails = false);
    }

    pub(super) fn handover(&self) {
        #[derive(Clone, Copy, PartialEq)]
        enum Use {
            Target,
            TextureRead,
            VertexBuffer,
            VertexTexture,
            CpuSync,
        }
        use Use::*;
        self.connect(true);
        mip::update(|s| s.failed_receipt = 0);
        for usage in [Target, TextureRead, VertexBuffer, VertexTexture, CpuSync] {
            let ticket = Ticket::default();
            Pass::desktop(&ticket, 50, 5).submit();
            let next = if usage == Target {
                Pass::desktop(&ticket, 50, 5)
            } else {
                Pass::desktop(&ticket, 51, 6)
            };
            match usage {
                Target => {}
                VertexBuffer => next.buffer(
                    &Buffer {
                        handle: 50,
                        owned_bo: 1,
                        ..Buffer::default()
                    },
                    true,
                ),
                _ => {
                    let bo = next.wrap(Client::new(
                        50,
                        50 * 16384,
                        8192,
                        usage != CpuSync,
                        true,
                        true,
                    ));
                    if usage == VertexTexture {
                        // SAFETY: This pass has exclusive use until submission.
                        unsafe { (*bo).binning = true };
                    }
                }
            }
            let before = mip::state().waited_writers;
            next.submit();
            let waits = matches!(usage, VertexBuffer | VertexTexture | CpuSync);
            let binning = matches!(usage, VertexBuffer | VertexTexture);
            assert_eq!(ticket.count(), if waits { 1 } else { 2 });
            assert_eq!(mip::state().waited_writers - before, u32::from(binning));
            mfrp_desktop_barrier();
            assert!(ticket.finish());
            assert_eq!(ticket.count(), 0);
        }

        // Vertex reads can overlap each other and a CPU read. A preceding
        // write forces both readers to wait.
        for writes in [false, true] {
            let vertices = Buffer {
                handle: 60,
                va: 60 * 16384,
                owned_bo: 1,
                ..Buffer::default()
            };
            let ticket = Ticket::default();
            let first = Pass::desktop(&ticket, 50, 5);
            let second = Pass::desktop(&ticket, 51, 6);
            first.buffer(&vertices, !writes);
            second.buffer(&vertices, true);
            first.submit();
            mfrp_wait_writes(60, 60 * 16384);
            assert_eq!(ticket.count(), u32::from(!writes));
            second.submit();
            assert_eq!(ticket.count(), 2 - u32::from(writes));
            mfrp_desktop_barrier();
            assert!(ticket.finish());
        }

        let texture = Texture {
            handle: 50,
            va: 50 * 16384,
            width: 32,
            height: 16,
            pitch: 128,
            pixel_format: 70,
            gpu_clean: 1,
            owned_bo: 1,
            ..Texture::default()
        };
        self.queued_copies(&texture, 1);

        // The compositor waits only for the named surface, under any handle.
        for same in [false, true] {
            let ticket = Ticket::default();
            Pass::desktop(&ticket, 50, 5).submit();
            assert_eq!(ticket.count(), 1);
            mfrp_wait_surface(99, if same { 5 } else { 6 });
            assert_eq!(ticket.count(), u32::from(!same));
            mfrp_desktop_barrier();
            assert!(ticket.finish());
        }

        let mut chain = Texture {
            levels: 3,
            ..texture
        };
        chain.level_offset[..3].copy_from_slice(&[0, 2048, 2560]);
        chain.level_pitch[..3].copy_from_slice(&[128, 64, 64]);
        self.queued_copies(&chain, 3);

        // An unqueued copy waits for the pass that drew its source.
        let ticket = Ticket::default();
        Pass::desktop(&ticket, 50, 5).submit();
        let next = Pass::new();
        let direct = self.device.tfu_count();
        let mut error = [0; 128];
        self.shadow(&next, &texture, RGBA8_UNORM, &mut error);
        next.copy(&mut error);
        assert_eq!(self.device.tfu_count(), direct + 1);
        assert_eq!(ticket.count(), 0);
        self.release(next);
        self.disconnect();
        println!(
            "PASS passes follow each other without a wait unless the CPU or the geometry step needs the memory"
        );
    }
}
