//! Build the provider against the scripted engine, software decoder and
//! VideoToolbox in tests/hevc/provider_parity.c, sharing all native layouts.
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

// Only this target binds the provider's session operations to the scripts in
// provider_parity.c. Only these scripted calls need the engine.h table.
#[allow(
    unsafe_code,
    reason = "scripted engine.h symbols from provider_parity.c"
)]
mod engine {
    use crate::engine_client::{Info, Sand, Status};
    use crate::native_client::Client;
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

    unsafe extern "C" fn software_open(p: Object, first: *const c_void) -> Object {
        // SAFETY: Both provider and immutable sample fields survive the call.
        unsafe { provider_ffi::software_open(p.cast(), first.cast()) }
    }

    unsafe extern "C" fn software_take(
        p: Object,
        session: Object,
        sample: Object,
        status: &mut Status,
    ) -> Object {
        // SAFETY: The script lends a live session, retained sample and status slot.
        unsafe { provider_ffi::software_take(p.cast(), session, sample.cast(), status) }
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
            software_give: software_session::give,
            software_take,
            software_close: software_session::software_close,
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
    reason = "scripted software.h symbols from provider_parity.c"
)]
mod software_session {
    use crate::sample_abi::Kept;
    use core::ffi::c_void;

    type Context = *mut c_void;
    pub(crate) type Session = c_void;

    // SAFETY: The script checks the attributes, borrows each Kept for one call
    // and returns a retained image or null via the software.h interface.
    unsafe extern "C" {
        #[link_name = "mhs_resolve"]
        pub(crate) safe fn resolve() -> bool;
        #[link_name = "mhs_making"]
        pub(crate) safe fn making() -> bool;
        #[link_name = "mhs_open"]
        pub(crate) fn open(first: *const Kept, attributes: *const c_void) -> Context;
        #[link_name = "mhs_give"]
        pub(crate) fn give(session: Context, sample: Context, hidden: bool, reset: bool);
        fn mhs_take(session: Context, sample: *mut Kept, status: *mut i32) -> Context;
        #[link_name = "mhs_close"]
        pub(crate) fn software_close(session: Context);
    }

    /// # Safety
    /// Supply a scripted session and a live sample.
    pub(crate) unsafe fn take(session: Context, sample: *mut Kept) -> (Context, i32) {
        let mut status = 0;
        // SAFETY: The script writes this local result before returning the image.
        let image = unsafe { mhs_take(session, sample, &mut status) };
        (image, status)
    }
}

#[allow(
    unsafe_code,
    reason = "scripted sand.h conversion from provider_parity.c"
)]
mod sand_ffi {
    use crate::engine_client::{Planes, Sand};

    // SAFETY: The script checks the locked planes while both descriptors are live.
    unsafe extern "C" {
        #[link_name = "sand_convert"]
        pub(crate) fn convert(picture: &Sand, out: &Planes, from: u32, to: u32) -> bool;
    }
}
