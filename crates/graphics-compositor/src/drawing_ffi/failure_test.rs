//! GPU failure and retry workload from test_compositor_failures.c at db575946.
use super::{ClientDraw, DrawOps, Source, submit, submit_clear};
use crate::order::{self, Jobs};
use crate::order_ffi::{self, Native};
use crate::runtime_ffi;
use core::ptr::{from_ref, null, null_mut};
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
use pectin_graphics_v3d::failures;

const SECOND: u64 = 1_000_000_000;
static NOW: AtomicU64 = AtomicU64::new(100 * SECOND);

pub(crate) fn now_ns() -> u64 {
    NOW.load(Relaxed)
}

fn advance(ns: u64) {
    NOW.fetch_add(ns, Relaxed);
}

// The executable owns one fixed backend. Each picture drains its queue
// before releasing its vertex and target descriptors.
struct Renderer<'a> {
    draw: &'a DrawOps<'a>,
    order: &'a Native,
    dst: Source,
}

impl Renderer<'_> {
    fn enabled(&self) -> bool {
        // SAFETY: The probe takes the compositor lock only when a retry is due.
        unsafe { self.draw.session.enabled() }
    }

    fn picture(&self, faulty: bool) -> bool {
        // mfws_vertex has ten floats with position first and alpha last.
        let mut vertices = [[0_f32; 10]; 4];
        for (i, v) in vertices.iter_mut().enumerate() {
            v[0] = if i & 1 != 0 { 40. } else { 8. };
            v[1] = if i & 2 != 0 { 40. } else { 8. };
            v[9] = 1.;
        }
        let picture = ClientDraw {
            dst: self.dst.clone(),
            fs: 1, // MFWS_FS_COLOR
            clip_x1: 64,
            clip_y1: 64,
            verts: vertices.as_ptr().cast(),
            count: 4,
            strip: 1,
            ..ClientDraw::default()
        };
        // SAFETY: The previous picture has drained. The native device, target
        // and four initialized strip vertices stay live through this flush.
        // Its opaque timing key identifies the picture's unique call site.
        let (drawn, count) = unsafe {
            failures::reset(faulty);
            let drawn = submit(self.draw, 1, from_ref(&picture).cast(), null_mut()) != 0;
            order_ffi::flush(
                self.draw.session,
                self.order,
                Self::picture as *const () as usize,
            );
            (drawn, failures::submitted())
        };
        assert_eq!(count, u32::from(drawn && !faulty));
        drawn
    }

    fn fail(&self) {
        assert!(self.picture(true));
        // SAFETY: The failed synchronous submit has returned with an empty log.
        unsafe { failures::reset(false) };
    }

    fn held_clear(&self) {
        let color = [0., 0., 0., 1.];
        // SAFETY: A complete destination and its color outlive the unlocked call.
        assert!(unsafe { submit_clear(self.draw, 1, &self.dst, &color) });
        // SAFETY: The native lock serializes the queue and recovery. Each
        // state borrow ends before the next operation can replace a recording.
        let (before, after) = unsafe {
            self.draw.session.locked(|| {
                let mut jobs = self.order.driver();
                order::submit(&mut jobs, order::QUEUE);
                let before = jobs.state().held.active;
                (*self.order.finish).waits.recover(c"test");
                (before, jobs.state().held.active)
            })
        };
        assert!(before);
        assert!(!after && !self.enabled());
    }
}

/// # Safety
/// Run once at startup with no concurrent renderer clients. Both tables
/// must belong to the same uninitialized process-wide compositor.
pub(crate) unsafe fn run(draw: &DrawOps<'_>, order: &Native) {
    // SAFETY: The exclusive startup and lock cover installation and initial
    // allocations. The backend and its mapped target live until exit.
    let (handle, va) =
        unsafe {
            let (ops, backend) = failures::start();
            assert!(draw.session.locked(|| {
                runtime_ffi::install_backend(draw.setup, ops, backend, null(), null())
            }));
            failures::target((*order.finish).device, 64 * 64 * 4).expect("target allocation")
        };
    let mut dst = Source {
        va,
        width: 64,
        height: 64,
        pitch: 256,
        len: 64 * 64 * 4,
        bpp: 4,
        ..Source::default()
    };
    dst.reference.handle = handle;
    let renderer = Renderer { draw, order, dst };
    assert!(renderer.picture(false));

    // Isolated failures cost only their own job.
    for _ in 0..20 {
        renderer.fail();
        assert!(renderer.picture(false));
        advance(11 * SECOND);
    }
    for _ in 0..4 {
        assert!(renderer.enabled());
        renderer.fail();
    }
    assert!(!renderer.enabled() && !renderer.picture(false));
    advance(SECOND - 1);
    assert!(!renderer.picture(false));
    advance(1);
    assert!(renderer.picture(false));

    // A failure on retry doubles the pause up to a minute.
    for pause in [2_u64, 4, 8, 16, 32, 64, 128] {
        renderer.fail();
        assert!(!renderer.enabled());
        advance(pause.min(60) * SECOND - 1);
        assert!(!renderer.enabled());
        advance(1);
        assert!(renderer.picture(false));
    }

    // Sustained recovery resets the threshold and initial pause.
    advance(11 * SECOND);
    for _ in 0..3 {
        renderer.fail();
    }
    assert!(renderer.picture(false));
    renderer.fail();
    assert!(!renderer.enabled());
    advance(SECOND);
    assert!(renderer.picture(false));

    renderer.fail();
    advance(2 * SECOND);
    renderer.held_clear();
    std::println!("PASS compositor failures: single, in a row, pauses and recovery");
}
