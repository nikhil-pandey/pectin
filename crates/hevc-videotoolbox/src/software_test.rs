//! Exercise the software decoder against a process-local VideoToolbox mock.
//! Keep real dlsym, pthreads and packed framework callbacks in the call path.
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

#[allow(
    dead_code,
    reason = "The engine and replay list have separate workloads"
)]
mod ffi;
mod framework;
#[allow(
    dead_code,
    reason = "The test uses the sample parser without a replay queue"
)]
mod kept;
mod sample_abi;
mod software;
mod threads;

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use ffi::engine_samples::{Input, Snapshot};
use ffi::software_ffi as decoder;
use platform::CFRelease;
use sample_abi::Kept;

mod platform {
    // SAFETY: The native mock owns all retained framework objects.
    #[allow(unsafe_code, reason = "Match the provider's CoreFoundation import")]
    unsafe extern "C" {
        pub(crate) fn CFRelease(object: *const core::ffi::c_void);
    }
}

#[derive(Default)]
#[repr(C)]
struct Responses {
    format: i32,
    session: i32,
    property: i32,
    block: i32,
    sample: i32,
    decode: i32,
    callback: i32,
    deliver_on_wait: u32,
    hardware: bool,
    hidden: bool,
    background: bool,
    hold_block: bool,
}

#[repr(C)]
struct Observations {
    waits: u32,
    resets: u32,
    invalidations: u32,
    specification: u32,
    yes: u32,
    no: u32,
    format: u32,
    session: u32,
    sample: u32,
    block: u32,
    image: u32,
}

// SAFETY: tests/hevc/software_framework.c copies each reply and lends its
// static objects to this one sequential workload. Only the mock changes counts.
#[allow(
    unsafe_code,
    reason = "Script the native framework symbols resolved by the decoder"
)]
unsafe extern "C" {
    static software_image: AtomicU32;
    static software_attributes: AtomicU32;
    fn CFRetain(object: *const c_void) -> *const c_void;
    fn software_script(picture: *mut Kept, making: extern "C" fn() -> bool, replies: &Responses);
    fn software_observe() -> Observations;
    fn software_complete();
}

// The framework calls this on the creating thread and a second pthread.
extern "C" fn making() -> bool {
    decoder::making()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    BadFormat,
    BadSession,
    Hardware,
    UnknownProperty,
    Normal,
    Hidden,
    Background,
    OnWait,
    NoOutput,
    BadBlock,
    BadSample,
    Refused,
    CallbackThenRefused,
    HeldBlock,
}

impl Case {
    fn responses(self) -> Responses {
        let mut reply = Responses::default();
        match self {
            Self::BadFormat => reply.format = -1,
            Self::BadSession => reply.session = -2,
            Self::Hardware => reply.hardware = true,
            Self::UnknownProperty => reply.property = -3,
            Self::Normal => (),
            Self::Hidden => reply.hidden = true,
            Self::Background => reply.background = true,
            Self::OnWait => reply.deliver_on_wait = 1,
            Self::NoOutput => reply.deliver_on_wait = 2,
            Self::BadBlock => reply.block = -4,
            Self::BadSample => reply.sample = -5,
            Self::Refused => reply.decode = -6,
            Self::CallbackThenRefused => {
                reply.callback = 7;
                reply.decode = -6;
            }
            Self::HeldBlock => reply.hold_block = true,
        }
        reply
    }
}

#[test]
#[allow(
    unsafe_code,
    reason = "Drive the retained sample and synchronous native framework mock"
)]
fn session_callbacks_errors_and_reference_ownership() {
    use Case::*;

    assert!(decoder::resolve() && decoder::resolve() && !decoder::making());
    let sample = Input::new(&[2, 38, 1], 1)
        .unwrap()
        .prepare(&Snapshot::default(), 0, false);
    let picture = sample.address();
    // SAFETY: No session has seen the sample. An empty snapshot must be
    // refused before the script is used, then the sole owner installs a VPS.
    unsafe {
        assert!(decoder::open(picture, null()).is_null());
        assert!(ffi::add_set(&mut (*picture).sets, &[64, 1, 0]));
    }
    let image = (&raw const software_image).cast::<c_void>().cast_mut();
    for case in [
        BadFormat,
        BadSession,
        Hardware,
        UnknownProperty,
        Normal,
        Hidden,
        Background,
        OnWait,
        NoOutput,
        BadBlock,
        BadSample,
        Refused,
        CallbackThenRefused,
        HeldBlock,
    ] {
        let attributes = if case == BadSession {
            null()
        } else {
            (&raw const software_attributes).cast()
        };
        // SAFETY: The sample and static attributes remain live through close.
        // The mock copies the reply and joins its factory check before returning.
        let (session, opened) = unsafe {
            software_script(picture, making, &case.responses());
            let session = decoder::open(picture, attributes);
            (session, software_observe())
        };
        assert!(!decoder::making());
        assert_eq!((opened.specification, opened.yes, opened.no), (0, 0, 0));
        if matches!(case, BadFormat | BadSession | Hardware) {
            assert!(session.is_null());
            assert_eq!((opened.format, opened.session), (0, 0));
            assert_eq!(opened.invalidations, u32::from(case == Hardware));
            continue;
        }
        assert!(!session.is_null());
        // SAFETY: The preceding session closed before this sample is reused.
        // The mock joins any background delivery or defers it until a wait.
        let (out, status) = unsafe {
            (*picture).number = u64::MAX - case as u64;
            if case == Normal {
                (*picture).image = CFRetain(image).cast_mut();
            }
            decoder::give(session, picture, case == Hidden, case == Normal);
            // The three refused opens consume the first three session numbers.
            assert_eq!((*picture).given, case as u64 + 1);
            assert_eq!(software_observe().resets, u32::from(case == Normal));
            decoder::take(session, picture)
        };
        if case == Refused {
            // SAFETY: The mock still owns the delayed callback. Its rejection
            // reference is owed until close and a late success cannot replace it.
            unsafe {
                software_complete();
                assert_eq!((*picture).status, -6);
            }
        }
        let expected = match case {
            BadBlock => -4,
            BadSample => -5,
            Refused => -6,
            NoOutput => -12911,
            CallbackThenRefused => 7,
            _ => 0,
        };
        assert_eq!(status, expected, "{case:?}");
        let got_image = expected >= 0 && case != Hidden;
        assert_eq!(out, if got_image { image } else { null_mut() });
        // SAFETY: The worker owns the returned image and all sample fields
        // until the next callback. No background thread survives give.
        unsafe {
            assert!((*picture).image.is_null());
            assert_eq!(software_observe().image, u32::from(got_image));
            if got_image {
                assert_eq!(decoder::take(session, picture), (null_mut(), expected));
                CFRelease(out);
            }
            let held = if expected < 0 || case == HeldBlock {
                2
            } else {
                1
            };
            assert_eq!((*picture).refs.load(SeqCst), held);
            decoder::close(session);
            let closed = software_observe();
            assert_eq!(
                (closed.format, closed.session, closed.sample, closed.block),
                (0, 0, 0, 0)
            );
            assert_eq!((*picture).refs.load(SeqCst), 1);
            assert_eq!(closed.invalidations, 1);
            assert_eq!(
                closed.waits,
                if matches!(case, OnWait | NoOutput) {
                    2
                } else {
                    1
                }
            );
            assert_eq!(closed.resets, u32::from(case == Normal));
            if case == NoOutput {
                assert_eq!((*picture).image, image);
                assert_eq!(closed.image, 1);
                CFRelease(image);
                (*picture).image = null_mut();
            }
        }
    }
    drop(sample);
    // SAFETY: All callbacks have drained and the native mock is still loaded.
    assert_eq!(unsafe { software_observe() }.image, 0);
}
