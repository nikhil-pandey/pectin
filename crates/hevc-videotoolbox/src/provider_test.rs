//! Build the provider against the scripted engine, software decoder and
//! VideoToolbox in tests/hevc/provider_framework.c, sharing all native layouts.
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[allow(
    dead_code,
    reason = "status values also come from the native test engine"
)]
mod engine_client;
mod framework;
mod hook;
#[path = "comparison/client.rs"]
mod native_client;
mod provider;
mod provider_ffi;
mod sample_abi;
#[allow(
    dead_code,
    reason = "only the CMTime layout and status are used by the provider"
)]
mod software;

#[repr(C)]
#[derive(Debug, PartialEq, Eq)]
struct Report {
    registered: u32,
    notes: u32,
    created: u32,
    destroyed: u32,
    finished: u32,
    offers: u32,
    copies: u32,
    parameters: u32,
    submissions: u32,
    emissions: u32,
    removed: u32,
    locks: u32,
    unlocks: u32,
    gives: u32,
    closes: u32,
    shown: i64,
    flags: u32,
    status: i32,
    info: u32,
    format: u32,
    width: u32,
    height: u32,
    planes: [[u8; 96]; 2],
}

const _: () = {
    assert!(size_of::<Report>() == 288 && align_of::<Report>() == 8);
    assert!(core::mem::offset_of!(Report, shown) == 64);
    assert!(core::mem::offset_of!(Report, flags) == 72);
    assert!(core::mem::offset_of!(Report, planes) == 96);
};

#[allow(unsafe_code, reason = "one call into the native VideoToolbox fixture")]
fn exercise_provider() -> Report {
    use core::mem::MaybeUninit;

    // SAFETY: The fixture fills the whole report synchronously and retains no pointer.
    unsafe extern "C" {
        fn provider_exercise(out: *mut Report);
    }
    let mut out = MaybeUninit::uninit();
    // SAFETY: This executable has one test. Its process-wide fixture runs once
    // and supplies every field of the checked C layout before returning.
    unsafe {
        provider_exercise(out.as_mut_ptr());
        out.assume_init()
    }
}

#[test]
fn registration_sessions_and_cropped_frames() {
    // The source is a continuous byte ramp with 96 bytes per plane. Cropping
    // starts four bytes into luma row two and interleaved chroma row one.
    let mut planes = [[0; 96]; 2];
    for (plane, rows, first) in [(0, 4, 36), (1, 2, 116)] {
        for row in 0..rows {
            for column in 0..8 {
                let offset = row * 16 + column;
                planes[plane][offset] = first + offset as u8;
            }
        }
    }
    let expected = Report {
        registered: 5,
        notes: 10, // Five registrations, two factory refusals and three starts.
        created: 3,
        destroyed: 3,
        finished: 1,
        offers: 4,
        copies: 2,
        parameters: 2,
        submissions: 2,
        emissions: 11, // One hardware frame, eight statuses and two software frames.
        removed: 1,
        locks: 3,
        unlocks: 3,
        gives: 1,
        closes: 3,
        shown: i64::MIN,
        flags: 0,
        status: 0,
        info: 0,
        format: u32::from_be_bytes(*b"xf20"),
        width: 4,
        height: 4,
        planes,
    };
    assert_eq!(exercise_provider(), expected);
}

// Only this target binds the provider's session operations to the scripts in
// provider_framework.c. Only these scripted calls need the engine.h table.
#[allow(
    unsafe_code,
    reason = "scripted engine.h symbols from provider_framework.c"
)]
mod engine {
    use crate::engine_client::{Info, Sand, Status};
    use crate::native_client::Client;
    use crate::sample_abi::Kept;
    use crate::{provider_ffi, software_session};
    use core::ffi::{CStr, c_char, c_void};
    use core::ptr::{NonNull, null_mut};

    pub(crate) type Engine = c_void;

    // SAFETY: The script copies Client, lends the engine until destroy and
    // consumes only the borrowed bytes and result slots described by engine.h.
    unsafe extern "C" {
        fn mhe_probe(data: *const u8, size: usize, info: *mut Info) -> Status;
        fn mhe_create(
            data: *const u8,
            size: usize,
            client: &Client,
            out: *mut *mut Engine,
        ) -> Status;
        fn mhe_create_software(
            data: *const u8,
            size: usize,
            client: &Client,
            out: *mut *mut Engine,
        ) -> Status;
        fn mhe_parameters(engine: NonNull<Engine>, data: *const u8, size: usize) -> Status;
        fn mhe_decode(
            engine: NonNull<Engine>,
            data: *const u8,
            size: usize,
            token: *mut c_void,
            shown: i64,
            flags: u32,
        ) -> Status;
        #[link_name = "mhe_available"]
        pub(crate) safe fn available() -> bool;
        #[link_name = "mhe_in_software"]
        pub(crate) fn in_software(engine: NonNull<Engine>) -> bool;
        #[link_name = "mhe_finish"]
        pub(crate) fn finish(engine: NonNull<Engine>);
        #[link_name = "mhe_destroy"]
        pub(crate) fn destroy(engine: NonNull<Engine>);
    }

    pub(crate) fn probe(data: &[u8]) -> Option<Info> {
        let mut info = Info::default();
        // SAFETY: The immutable header and disjoint result live through this call.
        let status = unsafe { mhe_probe(data.as_ptr(), data.len(), &mut info) };
        (status == Status::Ok).then_some(info)
    }

    type Object = *mut c_void;

    unsafe extern "C" fn take(p: Object, _: Object, picture: &Sand, range: u32) -> Object {
        // SAFETY: The script lends a synchronized frame to its live provider.
        unsafe { provider_ffi::take(p.cast(), picture, range) }
    }

    unsafe extern "C" fn emit(
        p: Object,
        token: Object,
        status: Status,
        image: Object,
        asynchronous: bool,
    ) {
        // SAFETY: The script transfers the accepted token and owned image once.
        unsafe { provider_ffi::emit(p.cast(), token, status, image, asynchronous) }
    }

    // engine.h passes a void * session. The software.h functions taking
    // struct mhs * cannot be installed directly in the engine callback table.
    unsafe extern "C" fn software_open(p: Object, first: *const Kept) -> Object {
        // SAFETY: Both provider and immutable sample fields survive the call.
        unsafe { provider_ffi::software_open(p.cast(), first).cast() }
    }

    unsafe extern "C" fn software_give(
        session: Object,
        sample: *mut Kept,
        hidden: bool,
        reset: bool,
    ) {
        // SAFETY: The script lends the open session and a live sample for this call.
        unsafe { software_session::give(session.cast(), sample, hidden, reset) }
    }

    unsafe extern "C" fn software_take(
        p: Object,
        session: Object,
        sample: *mut Kept,
        status: &mut Status,
    ) -> Object {
        // SAFETY: The script lends a live session, retained sample and status slot.
        unsafe { provider_ffi::software_take(p.cast(), session.cast(), sample, status) }
    }

    unsafe extern "C" fn software_close(session: Object) {
        // SAFETY: The script returns its sole session reference after the last call.
        unsafe { software_session::close(session.cast()) }
    }

    unsafe extern "C" fn note(what: *const c_char, value: i32) {
        // SAFETY: engine.h lends a terminated message through this call.
        provider_ffi::note(unsafe { CStr::from_ptr(what) }, value);
    }

    /// # Safety
    /// Keep the copied client and its context live until the script destroys the engine.
    pub(crate) unsafe fn create(
        data: &[u8],
        provider: *mut provider_ffi::Provider,
        software: bool,
    ) -> Option<NonNull<Engine>> {
        let client = Client {
            context: provider.cast(),
            take,
            emit,
            software_open,
            software_give,
            software_take,
            software_close,
            note,
        };
        let mut engine = null_mut();
        let create = if software {
            mhe_create_software
        } else {
            mhe_create
        };
        // SAFETY: The caller supplies the callbacks. The script writes the owner on success.
        let status = unsafe { create(data.as_ptr(), data.len(), &client, &mut engine) };
        if status != Status::Ok {
            return None;
        }
        NonNull::new(engine)
    }

    /// # Safety
    /// Supply the script's live engine.
    pub(crate) unsafe fn parameters(engine: NonNull<Engine>, data: &[u8]) -> Status {
        // SAFETY: The script reads the borrowed header during this call.
        unsafe { mhe_parameters(engine, data.as_ptr(), data.len()) }
    }

    /// # Safety
    /// Supply the script's live engine and frame token.
    pub(crate) unsafe fn decode(
        engine: NonNull<Engine>,
        data: Option<&[u8]>,
        token: *mut c_void,
        shown: i64,
        flags: u32,
    ) -> Status {
        let (bytes, size) = data.map_or((core::ptr::null(), 0), |data| (data.as_ptr(), data.len()));
        // SAFETY: The script borrows the sample and token during this call.
        unsafe { mhe_decode(engine, bytes, size, token, shown, flags) }
    }
}

#[allow(
    unsafe_code,
    reason = "scripted software.h symbols from provider_framework.c"
)]
mod software_session {
    use crate::sample_abi::Kept;
    use core::ffi::c_void;

    type Context = *mut c_void;

    // The C script owns the opaque struct mhs behind this handle.
    #[repr(C)]
    pub(crate) struct Session {
        _private: [u8; 0],
    }

    // SAFETY: The script checks the attributes, borrows each Kept for one call
    // and returns a retained image or null via the software.h interface.
    unsafe extern "C" {
        #[link_name = "mhs_resolve"]
        pub(crate) safe fn resolve() -> bool;
        #[link_name = "mhs_making"]
        pub(crate) safe fn making() -> bool;
        #[link_name = "mhs_open"]
        pub(crate) fn open(first: *const Kept, attributes: *const c_void) -> *mut Session;
        #[link_name = "mhs_give"]
        pub(crate) fn give(session: *mut Session, sample: *mut Kept, hidden: bool, reset: bool);
        fn mhs_take(session: *mut Session, sample: *mut Kept, status: *mut i32) -> Context;
        #[link_name = "mhs_close"]
        pub(crate) fn close(session: *mut Session);
    }

    /// # Safety
    /// Supply a scripted session and a live sample.
    pub(crate) unsafe fn take(session: *mut Session, sample: *mut Kept) -> (Context, i32) {
        let mut status = 0;
        // SAFETY: The script writes this local result before returning the image.
        let image = unsafe { mhs_take(session, sample, &mut status) };
        (image, status)
    }
}

#[allow(
    unsafe_code,
    reason = "scripted sand.h conversion from provider_framework.c"
)]
mod sand_ffi {
    use crate::engine_client::{Planes, Sand};

    // SAFETY: The script checks the locked planes while both descriptors are live.
    unsafe extern "C" {
        #[link_name = "sand_convert"]
        pub(crate) fn convert(picture: &Sand, out: &Planes, from: u32, to: u32) -> bool;
    }
}
