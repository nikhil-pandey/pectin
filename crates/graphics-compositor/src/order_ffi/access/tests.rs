//! Parked BO pointer rebasing and read overlap from order_parity.c at fafb5ff3.
use super::{Buffer, Buffers, Incoming, Raster, SurfaceRef};
use crate::batch::Batch;
use crate::geometry::Rect;
use crate::order::{
    self,
    tests::{Driver, LARGE, SMALL},
};
use crate::runtime::tests::BACKEND;
use core::mem::size_of_val;
use core::ptr::from_ref;

fn buffer(handle: u32, surface_id: u32) -> Buffer {
    let mut bo = Buffer::default();
    bo.handle = handle;
    bo.surface_id = surface_id;
    bo
}

#[test]
fn parked_dependencies() {
    let _lock = BACKEND.lock().unwrap();
    for flags in 0..1024 {
        let aside = flags & 1 != 0;
        let mut jobs = Driver::new(64 | if aside { 4 } else { 3 });
        jobs.open.target = LARGE;
        let home = [
            buffer(7, 21),
            buffer(if flags & 2 != 0 { 9 } else { 77 }, 0),
        ];
        let copy = [
            home[0].clone(),
            buffer(81, if flags & 4 != 0 { 21 } else { 22 }),
        ];
        let external = buffer(88, if flags & 8 != 0 { 21 } else { 25 });
        let list = [from_ref(&home[0]), from_ref(&home[1]), from_ref(&external)];
        let reads = [
            SurfaceRef {
                handle: if flags & 16 != 0 { 7 } else { 17 },
                surface_id: 0,
            },
            SurfaceRef {
                handle: 19,
                surface_id: if flags & 32 != 0 { 12 } else { 0 },
            },
        ];
        let buffers = Buffers {
            home: home.as_ptr().cast(),
            batch: if aside { copy.as_ptr() } else { home.as_ptr() }.cast(),
            size: size_of_val(&home),
            buffers: list.as_ptr(),
            count: 3,
            twin: 0,
            target: SurfaceRef {
                handle: 7,
                surface_id: 12,
            },
        };
        let rect = Rect {
            x0: 0,
            y0: 0,
            x1: 1,
            y1: 1,
        };
        let mut raster = Raster::from(&LARGE);
        raster.pitch += u32::from(flags & 128 != 0);
        let incoming = Incoming {
            dst: SurfaceRef {
                handle: 9,
                surface_id: 21,
            },
            reads: reads.as_ptr(),
            nreads: 2,
            area: (flags & 64 != 0).then_some((&raster, from_ref(&rect).cast())),
        };
        let candidate = Batch {
            active: !aside,
            parked: aside,
            draws: !aside,
            failed: false,
            second_store: false,
            copy: false,
            large_cache: false,
            large_upload: false,
        };
        let mut trace = None;
        let dst = (flags & 512 == 0).then_some(&SMALL);
        order::switch(&mut jobs, dst, candidate, 2048, |target| {
            let touches = |area: *const core::ffi::c_void| {
                assert!(!buffers.batch.is_null() && !area.is_null());
                flags & 256 != 0
            };
            let report = |dst, writes, samples, clean| {
                assert_eq!(dst, SMALL.handle);
                assert!(trace.replace((writes, samples, clean)).is_none());
            };
            // SAFETY: Both inline arrays have the same initialized BO layout.
            // The original array, copy, external BO, reads and rectangle live through this call.
            unsafe { buffers.passes(target, &incoming, touches, Some(report)) }
        });
        // In a parked job the second inline entry is resolved in the copy.
        // The third pointer always names the external object.
        let writes = flags & 8 != 0
            || if aside {
                flags & 4 != 0
            } else {
                flags & 2 != 0
            };
        let clean = flags & (64 | 128 | 256) == 64;
        let passes = !writes && (flags & 16 == 0 || clean) && flags & 32 == 0;
        assert_eq!(trace, Some((writes, flags & 48 != 0, clean)));
        assert_eq!(jobs.parked.active, passes);
        assert!(!jobs.open.active);
        let slots = jobs.queue.slots;
        if passes && !aside {
            assert_eq!((slots.parked, slots.current), (2, 3));
        }
        if !passes && aside {
            assert_eq!((slots.parked, slots.current), (-1, 0));
        }
    }
}
