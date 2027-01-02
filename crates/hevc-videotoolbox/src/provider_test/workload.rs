//! Existing constructor, registration, session, worker and failure sequence
//! from tests/hevc/provider_framework.c at 7fe014b1.
use super::mock::*;
use super::{
    Context, accepts, copy_property, copy_supported, decode, finalize, finish, invalidate,
    start_session,
};
use crate::Report;
use crate::engine_client::{Sand, Status};
use crate::sample_abi::Kept;
use crate::software::Time;
use core::ffi::c_char;
use core::ptr::{null, null_mut};

// SAFETY: The test build of the live native adapter exposes its constructor
// so the script can repeat it with each process name.
unsafe extern "C" {
    static mhp_install: unsafe extern "C" fn();
}

fn source(format: [u8; 4], width: u32, height: u32) {
    script(|s| {
        let image = &mut s.values[SOURCE];
        assert_eq!(image.refs, 0);
        image.format = u32::from_be_bytes(format);
        image.width = width;
        image.height = height;
    });
}

fn exercise_worker() {
    let client = script(|s| s.client.unwrap());
    let context = client.context;
    let token = handle(TOKEN);
    let picture = Sand {
        base: null(),
        bytes: 0,
        pitch: 0,
        chroma: 0,
        depth: 8,
        x: 0,
        y: 0,
        width: 4,
        height: 4,
    };
    // SAFETY: The live engine's copied client points to this session. The
    // scripted converter only inspects the descriptors. Each accepted image
    // is transferred to emit once before any new pool allocation.
    unsafe {
        script(|s| s.wrong_pool = true);
        assert!((client.take)(context, &picture, 0).is_null());
        script(|s| {
            assert_eq!(s.values[OUTPUT].refs, 0);
            s.wrong_pool = false;
        });
        let image = (client.take)(context, &picture, 0);
        assert_eq!(image, handle(OUTPUT));
        script(|s| assert_eq!(s.report.offers, 2));
        (client.emit)(context, token, Status::Ok, image, false);
        script(|s| {
            assert_eq!(s.values[OUTPUT].refs, 0);
            assert_eq!((s.report.status, s.report.info), (0, 0));
        });
        for (status, code, flags) in [
            (Status::Ok, 0, 1),
            (Status::Skipped, 0, 3),
            (Status::Leading, -17694, 11),
            (Status::Damaged, -12909, 1),
            (Status::NoReference, -17694, 11),
            (Status::Unsupported, -12910, 1),
            (Status::Dead, -12911, 1),
            (Status::TakenOver, -12909, 1),
        ] {
            (client.emit)(context, token, status, null_mut(), true);
            script(|s| assert_eq!((s.report.status, s.report.info), (code, flags)));
        }
    }

    // SAFETY: All-zero integers, bools, atomic counters and nullable pointers
    // form a valid header. The script never reads a flexible-array payload.
    let mut sample: Kept = unsafe { core::mem::zeroed() };
    sample.width = 4;
    sample.height = 4;
    let mut status = Status::Ok;
    // SAFETY: The provider, header and each software session stay live for
    // all callbacks. The script completes synchronously and borrows the sample.
    unsafe {
        let session = (client.software_open)(context, &sample);
        (client.software_close)(session);
        sample.depth = 8;
        let session = (client.software_open)(context, &sample);
        (client.software_give)(session, &mut sample, true, true);
        for (error, expected) in [
            (-17694, Status::NoReference),
            (-12911, Status::Dead),
            (-12903, Status::Dead),
            (-1, Status::Damaged),
        ] {
            script(|s| s.software_result = error);
            let image = (client.software_take)(context, session, &mut sample, &mut status);
            assert!(image.is_null() && status == expected);
        }
        script(|s| s.software_result = 0);
        source(*b"420f", 4, 4);
        let image = (client.software_take)(context, session, &mut sample, &mut status);
        assert!(status == Status::Ok && image == handle(SOURCE));
        script(|s| {
            assert_eq!(s.report.removed, 1);
            assert_eq!(s.report.format, u32::from_be_bytes(*b"420f"));
        });
        (client.emit)(context, token, status, image, true);
        (client.software_close)(session);
    }

    sample.left = 2;
    sample.top = 2;
    sample.depth = 10;
    sample.full_range = 1;
    // SAFETY: Both 96-byte planes are exclusively held by the script outside
    // take. No plane views survive another call to the provider. The returned
    // retained output is transferred to emit before closing the session.
    unsafe {
        let session = (client.software_open)(context, &sample);
        let image = (client.software_take)(context, session, &mut sample, &mut status);
        assert!(image.is_null() && status == Status::Damaged);
        script(|s| assert_eq!(s.values[SOURCE].refs, 0));
        source(*b"xf20", 6, 6);
        for (index, byte) in (*planes(true)).iter_mut().flatten().enumerate() {
            *byte = index as u8;
        }
        let image = (client.software_take)(context, session, &mut sample, &mut status);
        assert!(status == Status::Ok && image == handle(OUTPUT));
        script(|s| {
            assert_eq!(s.values[SOURCE].refs, 0);
            assert_eq!(s.report.format, u32::from_be_bytes(*b"xf20"));
        });
        let whole = &*planes(true);
        let output = &*planes(false);
        for index in 0..2 {
            for row in 0..(4 >> index) {
                let from = (row + (2 >> index)) * 16 + 4;
                let to = row * 16;
                assert_eq!(&output[index][to..to + 8], &whole[index][from..from + 8]);
                assert_eq!(output[index][to + 8], 0);
            }
        }
        (client.emit)(context, token, status, image, false);
        (client.software_close)(session);
    }
    script(|s| {
        assert_eq!((s.report.locks, s.report.unlocks), (3, 3));
        assert_eq!(s.values[OUTPUT].refs, 0);
    });
}

fn exercise_session(mut object: Context) {
    let token = handle(TOKEN);
    let session = handle(SESSION);
    let original = handle(ORIGINAL);
    let changed = handle(CHANGED);
    let mut property = null();
    // SAFETY: The registered factory supplied initialized storage and its
    // class slots have been checked. These handles remain live through cleanup.
    unsafe {
        assert_eq!(decode(object, token, SAMPLE, 0, null_mut()), -12903);
        assert_eq!(start_session(object, null_mut(), original), -12902);
        script(|s| s.subtype = u32::from_be_bytes(*b"dvhe"));
        assert_eq!(start_session(object, session, original), -12910);
        script(|s| {
            s.subtype = u32::from_be_bytes(*b"hvc1");
            s.multiview = true;
        });
        assert_eq!(start_session(object, session, original), -12910);
        script(|s| {
            s.multiview = false;
            s.alpha = true;
        });
        assert_eq!(start_session(object, session, original), -12910);
        script(|s| {
            s.alpha = false;
            s.entries = 2;
        });
        assert_eq!(start_session(object, session, original), -12910);
        script(|s| {
            s.entries = 1;
            s.offer_error = -17;
        });
        assert_eq!(start_session(object, session, original), -17);
        script(|s| {
            assert_eq!(s.report.destroyed, 1);
            s.offer_error = 0;
        });
        assert_eq!(start_session(object, session, original), 0);
        script(|s| assert_eq!(s.report.format, u32::from_be_bytes(*b"420v")));
        assert_eq!(start_session(object, session, original), -12902);
        script(|s| {
            assert_eq!(s.values[ORIGINAL].refs, 1);
            assert_eq!(s.values[DATA].refs, 0);
        });
        assert_ne!(accepts(object, changed), 0);
        config().write(0);
        assert_eq!(accepts(object, changed), 0);
        config().write(1);
        assert_eq!(copy_supported(object, &mut property), 0);
        CFRelease(property);
        assert_eq!(
            copy_property(object, c"other".as_ptr().cast(), null(), &mut property),
            -12900
        );
        assert_eq!(
            copy_property(object, c"hardware".as_ptr().cast(), null(), &mut property),
            0
        );
        assert_eq!(property, kCFBooleanTrue);
        CFRelease(property);
    }

    // SAFETY: The sample and output slot outlive each synchronous decode.
    // Only the valid four-byte blocks can be borrowed or copied.
    unsafe {
        script(|s| s.count = 2);
        assert_eq!(decode(object, token, SAMPLE, 0, null_mut()), -12909);
        script(|s| {
            s.count = 1;
            s.size = (64 << 20) + 1;
        });
        assert_eq!(decode(object, token, SAMPLE, 0, null_mut()), -12909);
        script(|s| {
            s.size = 4;
            s.segmented = true;
            s.copy_fails = true;
        });
        assert_eq!(decode(object, token, SAMPLE, 0, null_mut()), -12909);
        script(|s| {
            s.copy_fails = false;
            s.new_format = changed;
            s.parameter_result = Some(Status::NoReference);
        });
        assert_eq!(decode(object, token, SAMPLE, 0, null_mut()), -17694);
        script(|s| {
            assert_ne!(s.values[ORIGINAL].refs, 0);
            assert_eq!((s.values[CHANGED].refs, s.values[DATA].refs), (0, 0));
            s.parameter_result = Some(Status::Ok);
            s.reset = true;
            s.presentation = Time {
                value: -5,
                scale: 3,
                flags: 3,
                epoch: 0,
            };
        });
        let mut info = 0x80;
        assert_eq!(decode(object, token, SAMPLE, 7, &mut info), 0);
        assert_eq!(info, 0x81);
        script(|s| {
            assert_eq!((s.report.shown, s.report.flags), (-1_666_666, 15));
            assert_eq!(
                (
                    s.values[ORIGINAL].refs,
                    s.values[CHANGED].refs,
                    s.values[DATA].refs
                ),
                (0, 1, 0)
            );
            s.reset = false;
            s.segmented = false;
            s.presentation.flags = 5;
        });
        assert_eq!(decode(object, token, SAMPLE, 0, null_mut()), 0);
        script(|s| {
            assert_eq!((s.report.shown, s.report.flags), (i64::MIN, 0));
            assert_eq!((s.report.copies, s.report.parameters), (2, 2));
            s.new_format = null();
        });
    }

    exercise_worker();
    // SAFETY: No worker calls remain. Finalize the hardware session before
    // the software factory reuses its sole allocation. All header borrows
    // end before the next configuration change.
    unsafe {
        assert_eq!(finish(object), 0);
        script(|s| assert_eq!(s.report.finished, 1));
        assert_eq!(invalidate(object), 0);
        finalize(object);
        let software = script(|s| {
            assert_eq!(s.values[CHANGED].refs, 0);
            assert_eq!(s.report.destroyed, 2);
            s.factories[3].unwrap()
        });
        assert_eq!(
            software(u32::from_be_bytes(*b"hev1"), null(), &mut object),
            0
        );
        config().write(0);
        script(|s| {
            s.entries = 0;
            s.subtype = u32::from_be_bytes(*b"hev1");
        });
        assert_eq!(start_session(object, session, original), 0);
        assert_eq!(
            copy_property(object, c"hardware".as_ptr().cast(), null(), &mut property),
            0
        );
        assert_eq!(property, kCFBooleanFalse);
        CFRelease(property);
        finalize(object);
        config().write(1);
    }
    script(|s| {
        assert_eq!(s.values[ORIGINAL].refs, 0);
        assert_eq!(s.report.destroyed, 3);
    });
}

fn registration() {
    // The constructor saw WindowServer before this test began.
    assert!(ADDED.get().is_none());
    // SAFETY: The native constructor only reads the scripted program name
    // and supplies its process-lifetime logger. A mock header consists of
    // one borrowed path pointer, live until the last notification returns.
    unsafe {
        mhp_install();
        assert!(ADDED.get().is_none());
        quicktime();
        mhp_install();
        let added = ADDED.get().unwrap();
        added(null(), 0);
        let no_name: *const c_char = null();
        added((&raw const no_name).cast(), 0);
        let other = c"/VideoToolbox.framework/Versions/A/VideoToolbox.x".as_ptr();
        added((&raw const other).cast(), 0);
        let video =
            c"/System/Library/Frameworks/VideoToolbox.framework/Versions/A/VideoToolbox".as_ptr();
        let header = (&raw const video).cast();
        added(header, 0);
        script(|s| {
            assert_eq!(s.report.registered, 0);
            s.resolved = true;
        });
        added(header, 0);
        script(|s| {
            assert_eq!(s.report.registered, 2);
            assert!(s.factories[3..].iter().all(Option::is_some));
            s.available = true;
        });
        added(header, 0);
        added(header, 0);
        script(|s| {
            assert_eq!(s.report.registered, 5);
            assert!(s.factories[..3].iter().all(Option::is_some));
        });
    }
}

fn allocation_failures() {
    let mut object = null_mut();
    let factory = script(|s| s.factories[0].unwrap());
    // SAFETY: The prior session has finalized, leaving storage for a fresh
    // factory result. Failure output slots are disjoint and initially null.
    unsafe {
        assert_eq!(
            factory(u32::from_be_bytes(*b"hvc1"), null(), &mut object),
            0
        );
        for failure in 1..=2 {
            script(|s| s.fail_dictionary = failure);
            let mut result = null();
            assert_eq!(copy_supported(object, &mut result), -12904);
            assert!(result.is_null());
        }
        script(|s| s.fail_number = true);
        assert_eq!(
            start_session(object, handle(SESSION), handle(ORIGINAL)),
            -12904
        );
        script(|s| {
            s.fail_number = false;
            assert_eq!(s.report.created, s.report.destroyed);
            assert_eq!((s.values[ORIGINAL].refs, s.values[DATA].refs), (0, 0));
            s.check_releases();
        });
    }
}

pub(crate) fn exercise_provider() -> Report {
    registration();
    let factories = script(|s| s.factories.map(Option::unwrap));
    let mut object = storage();
    let hvc1 = u32::from_be_bytes(*b"hvc1");
    let hev1 = u32::from_be_bytes(*b"hev1");
    let dvhe = u32::from_be_bytes(*b"dvhe");
    // SAFETY: Registered factories accept a nullable allocator and result.
    // Only the final call succeeds and passes its object to the session.
    unsafe {
        assert_eq!(factories[0](hvc1, null(), null_mut()), -12902);
        assert_eq!(factories[3](hvc1, null(), &mut object), -12910);
        assert!(object.is_null());
        script(|s| s.making = true);
        assert_eq!(factories[1](hev1, null(), &mut object), -12910);
        assert_eq!(factories[4](dvhe, null(), &mut object), -12910);
        script(|s| {
            s.making = false;
            s.available = false;
        });
        assert_eq!(factories[0](hvc1, null(), &mut object), -12910);
        script(|s| s.available = true);
        assert_eq!(factories[0](hvc1, null(), &mut object), 0);
        assert_eq!(object, storage());
    }
    exercise_session(object);
    let mut report = script(|s| {
        s.check_releases();
        s.report
    });
    // SAFETY: The worker has released both planes. Snapshot every byte
    // and all counters before exercising the allocation failures.
    report.planes = unsafe { *planes(false) };
    allocation_failures();
    report
}
