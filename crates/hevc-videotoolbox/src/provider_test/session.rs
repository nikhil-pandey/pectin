//! The provider's scripted engine, SAND conversion and software session.
#![allow(
    unsafe_code,
    reason = "Script the provider's borrowed session and sample pointers"
)]

use crate::engine_client::{Sand, Status};
use crate::provider_ffi::{Provider, mock::*};
use crate::sample_abi::Kept;
use core::ffi::{CStr, c_void};
use core::mem::offset_of;

type Context = *mut c_void;
type Destination = *mut Provider;

// Retain the copied client and its original slot checks. Each entry points
// directly to a Rust operation for this workload.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Client {
    pub context: Destination,
    pub take: unsafe fn(Destination, &Sand, u32) -> Context,
    pub emit: unsafe fn(Destination, Context, Status, Context, bool),
    pub software_open: unsafe fn(Destination, *const Kept) -> Context,
    pub software_give: unsafe fn(Context, *mut Kept, bool, bool),
    pub software_take: unsafe fn(Destination, Context, *mut Kept, &mut Status) -> Context,
    pub software_close: unsafe fn(Context),
    pub note: fn(&CStr, i32),
}

const _: () = {
    assert!(size_of::<Client>() == 64 && align_of::<Client>() == 8);
    assert!(offset_of!(Client, context) == 0);
    assert!(offset_of!(Client, take) == 8 && offset_of!(Client, emit) == 16);
    assert!(offset_of!(Client, software_open) == 24 && offset_of!(Client, software_give) == 32);
    assert!(offset_of!(Client, software_take) == 40 && offset_of!(Client, software_close) == 48);
    assert!(offset_of!(Client, note) == 56);
};

pub(crate) mod engine {
    use super::*;
    use crate::engine_client::Info;
    use crate::provider_ffi;
    use core::ptr::NonNull;

    pub(crate) type Engine = c_void;

    fn check_header(data: &[u8]) {
        assert_eq!(data.as_ptr(), config().cast_const());
        assert_eq!(data.len(), 1);
        script(|s| assert_ne!(s.values[DATA].refs, 0));
    }

    pub(crate) fn available() -> bool {
        script(|s| s.available)
    }

    pub(crate) fn probe(data: &[u8]) -> Option<Info> {
        check_header(data);
        (data[0] != 0).then_some(Info {
            width: 4,
            height: 4,
            depth: 8,
            full_range: 0,
        })
    }

    /// # Safety
    /// The caller keeps the provider live until destruction.
    pub(crate) unsafe fn create(
        data: &[u8],
        context: Destination,
        software: bool,
    ) -> Option<NonNull<Engine>> {
        check_header(data);
        script(|s| {
            s.report.created += 1;
            s.client = Some(Client {
                context,
                take: provider_ffi::take,
                emit: provider_ffi::emit,
                software_open: provider_ffi::software_open,
                software_give: software_session::give,
                software_take: provider_ffi::software_take,
                software_close: software_session::close,
                note: provider_ffi::note,
            });
            s.in_software = software;
        });
        NonNull::new(handle(ENGINE))
    }

    pub(crate) fn parameters(engine: NonNull<Engine>, data: &[u8]) -> Status {
        assert_eq!(engine.as_ptr(), handle(ENGINE));
        check_header(data);
        script(|s| {
            s.report.parameters += 1;
            s.parameter_result.unwrap_or(Status::Ok)
        })
    }

    pub(crate) fn decode(
        engine: NonNull<Engine>,
        data: Option<&[u8]>,
        token: Context,
        shown: i64,
        flags: u32,
    ) -> Status {
        assert_eq!(engine.as_ptr(), handle(ENGINE));
        assert_eq!(token, handle(TOKEN));
        let data = data.unwrap();
        assert_eq!(data, b"HEVC");
        script(|s| {
            assert_eq!(data.as_ptr() != BYTES.as_ptr(), s.segmented);
            s.report.submissions += 1;
            s.report.shown = shown;
            s.report.flags = flags;
        });
        Status::Ok
    }

    /// # Safety
    /// The engine must remain live while the provider queries its state.
    pub(crate) unsafe fn in_software(engine: NonNull<Engine>) -> bool {
        assert_eq!(engine.as_ptr(), handle(ENGINE));
        script(|s| s.in_software)
    }

    pub(crate) fn finish(engine: NonNull<Engine>) {
        assert_eq!(engine.as_ptr(), handle(ENGINE));
        script(|s| s.report.finished += 1);
    }

    pub(crate) fn destroy(engine: NonNull<Engine>) {
        assert_eq!(engine.as_ptr(), handle(ENGINE));
        script(|s| {
            s.report.destroyed += 1;
            s.client = None;
        });
    }
}

pub(crate) mod sand_ffi {
    use super::*;
    use crate::engine_client::Planes;

    pub(crate) fn convert(picture: &Sand, out: &Planes, from: u32, to: u32) -> bool {
        assert_eq!((from, to), (0, picture.height));
        for index in 0..2 {
            assert_eq!(out.plane[index], plane(false, index).cast());
            assert_eq!(out.stride[index], 16);
        }
        true
    }
}

pub(crate) mod software_session {
    use super::*;
    use core::ptr::null_mut;

    pub(crate) type Session = c_void;

    pub(crate) fn resolve() -> bool {
        script(|s| s.resolved)
    }

    pub(crate) fn making() -> bool {
        script(|s| s.making)
    }

    /// # Safety
    /// The caller lends the immutable first sample for this call.
    pub(crate) unsafe fn open(first: *const Kept, attributes: *const c_void) -> *mut Session {
        // SAFETY: The sample is live and its geometry is initialized.
        let sample = unsafe { &*first };
        if sample.depth != 0 && sample.left == 0 && sample.top == 0 {
            assert_eq!(attributes, handle(ATTRIBUTES));
        } else {
            let value = script(|s| s.value(attributes));
            assert_eq!((value.width, value.height), (0, 0));
            let format = if sample.depth != 0 {
                u32::from_be_bytes(*b"xf20")
            } else {
                0
            };
            assert_eq!(value.format, format);
        }
        handle(SOFTWARE)
    }

    pub(crate) fn give(session: *mut Session, sample: *mut Kept, hidden: bool, first: bool) {
        assert_eq!(session, handle(SOFTWARE));
        assert!(!sample.is_null() && hidden && first);
        script(|s| s.report.gives += 1);
    }

    /// # Safety
    /// The caller owns the returned image until it is released.
    pub(crate) unsafe fn take(session: *mut Session, sample: *mut Kept) -> (Context, i32) {
        assert_eq!(session, handle(SOFTWARE));
        assert!(!sample.is_null());
        let result = script(|s| {
            assert_eq!(s.values[SOURCE].refs, 0);
            s.software_result
        });
        if result == 0 {
            (CFRetain(handle(SOURCE)).cast_mut(), 0)
        } else {
            (null_mut(), result)
        }
    }

    pub(crate) fn close(session: *mut Session) {
        assert_eq!(session, handle(SOFTWARE));
        script(|s| s.report.closes += 1);
    }
}
