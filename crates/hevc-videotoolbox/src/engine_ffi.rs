//! engine.h, the pinned worker mutex and the lifetime of a decode session.
#![allow(
    unsafe_code,
    reason = "Own native pthread storage, the engine handle and client callbacks"
)]

use super::kernel::{Connection, Frame};
use super::{Format, Job, Parser, Queue};
use crate::engine_client::{Info, Sand, Status};
#[cfg(not(test))]
use crate::provider_ffi;
use crate::sample_abi::Kept;
#[cfg(not(test))]
use crate::software_session::{self, Session};

#[cfg(not(test))]
type Destination = *mut provider_ffi::Provider;
#[cfg(test)]
use crate::native_client::Client as Destination;
#[cfg(test)]
type Session = c_void;
use crate::ffi::engine_samples::{Held, Snapshot};
use crate::threads::*;
use core::cell::UnsafeCell;
#[cfg(target_vendor = "apple")]
use core::ffi::c_char;
use core::ffi::{CStr, c_void};
use core::mem::{ManuallyDrop, size_of};
use core::ops::{Deref, DerefMut};
use core::ptr::{NonNull, null, null_mut};

type Object = *mut c_void;

#[repr(transparent)]
#[derive(Default)]
pub(super) struct Token(Object);
#[derive(Default)]
#[repr(transparent)]
pub(super) struct Image(Object);

impl Image {
    pub fn missing(&self) -> bool {
        self.0.is_null()
    }
}

// Only create() may turn the provider's address into callable operations.
// The provider owns the engine and lives through its last nested emission.
// The comparison replaces this address with a copy of the engine.h table.
#[derive(Clone, Copy)]
pub(super) struct Client(Destination);

#[cfg(not(test))]
impl Client {
    pub(super) fn note(&self, what: &CStr, value: i32) {
        provider_ffi::note(what, value);
    }

    /// # Safety
    /// Lend the first sample's immutable header and snapshot through open.
    unsafe fn start_software(&self, first: *const Kept) -> *mut Session {
        // SAFETY: The live provider borrows only the geometry and parameter sets.
        unsafe { provider_ffi::software_open(self.0, first) }
    }

    /// # Safety
    /// Keep the synchronized frame alive and exclude writes through this copy.
    unsafe fn copy_frame(&self, _: &Token, picture: &Sand, range: u32) -> Image {
        // SAFETY: take synchronizes and lends one completed frame through this call.
        Image(unsafe { provider_ffi::take(self.0, picture, range) })
    }

    pub(super) fn emit(&self, job: Job) {
        // SAFETY: The worker dequeued this job exactly once before unlocking.
        // The provider takes the token and image and may invalidate itself.
        unsafe {
            provider_ffi::emit(
                self.0,
                job.token.0,
                job.status,
                job.taken.0,
                job.asynchronous,
            )
        };
    }
}

impl Client {
    pub(super) fn wants(&self, sets: &Snapshot, length: u32) -> bool {
        if !sets.complete() {
            return true;
        }
        sets.with_probe(length, |first| {
            // SAFETY: The temporary header and snapshot outlive the probe session.
            unsafe { self.session(first) }.is_some()
        })
    }

    /// # Safety
    /// Supply a live sample or a temporary header with a retained snapshot.
    unsafe fn session(&self, first: *const Kept) -> Option<Software> {
        // SAFETY: Only the immutable fields are read synchronously during creation.
        let session = NonNull::new(unsafe { self.start_software(first) })?;
        Some(Software {
            session,
            client: *self,
        })
    }

    pub(super) fn open(&self, first: &Held) -> Option<Software> {
        // SAFETY: The retained sample and provider outlive the synchronous call.
        unsafe { self.session(first.address()) }
    }

    pub(super) fn take(
        &self,
        conn: &Connection,
        frame: &Frame,
        format: Format,
        token: &Token,
    ) -> Image {
        let Some((base, bytes)) = frame.synced(conn) else {
            return Image::default();
        };
        let info = format.info;
        let picture = Sand {
            base,
            bytes,
            pitch: frame.pitch,
            chroma: frame.chroma,
            depth: info.depth,
            x: format.left,
            y: format.top,
            width: info.width,
            height: info.height,
        };
        // SAFETY: The worker still holds the completed frame's use count.
        // The synchronized mapping and token live through the copy.
        unsafe { self.copy_frame(token, &picture, info.full_range) }
    }
}

pub(super) struct Software {
    session: NonNull<Session>,
    client: Client,
}

#[cfg(not(test))]
impl Software {
    pub fn give(&mut self, k: &Held, hidden: bool, reset: bool) {
        // SAFETY: Only the worker uses this session. The decoder retains the
        // sample for any asynchronous use before this call returns.
        unsafe { software_session::give(self.session.as_ptr(), k.address(), hidden, reset) };
    }

    pub fn take(&mut self, k: &Held, status: &mut Status) -> Image {
        // SAFETY: The worker retains k while the decoder waits for its image.
        Image(unsafe {
            provider_ffi::software_take(self.client.0, self.session.as_ptr(), k.address(), status)
        })
    }
}

#[cfg(not(test))]
impl Drop for Software {
    fn drop(&mut self) {
        // SAFETY: We own the sole worker-side session reference.
        unsafe { software_session::close(self.session.as_ptr()) }
    }
}

// pthread_t is an opaque pointer on Darwin and unsigned long on glibc.
#[cfg(target_vendor = "apple")]
type Thread = Object;
#[cfg(not(target_vendor = "apple"))]
type Thread = usize;
type Attributes = [u64; 8];

#[cfg(not(target_vendor = "apple"))]
#[repr(C)]
#[derive(Default)]
struct Time {
    seconds: i64,
    nanos: i64,
}

// SAFETY: LP64 pthread.h, unistd.h and time.h. The native layout checks in
// engine_parity.c and software_layout.c cover these opaque storage bounds.
unsafe extern "C" {
    fn calloc(count: usize, bytes: usize) -> Object;
    fn free(p: Object);
    fn pthread_create(
        thread: *mut Thread,
        attrs: *const Attributes,
        work: extern "C" fn(Object) -> Object,
        argument: Object,
    ) -> i32;
    fn pthread_attr_init(attrs: *mut Attributes) -> i32;
    fn pthread_attr_destroy(attrs: *mut Attributes) -> i32;
    fn pthread_attr_setdetachstate(attrs: *mut Attributes, state: i32) -> i32;
    fn pthread_self() -> Thread;
    fn pthread_equal(a: Thread, b: Thread) -> i32;
    fn pthread_cond_wait(change: *mut Condition, lock: *mut Mutex) -> i32;
    fn usleep(micros: u32) -> i32;
    #[cfg(target_vendor = "apple")]
    fn pthread_attr_set_qos_class_np(attrs: *mut Attributes, qos: u32, priority: i32) -> i32;
    #[cfg(target_vendor = "apple")]
    fn pthread_setname_np(name: *const c_char) -> i32;
    #[cfg(target_vendor = "apple")]
    fn clock_gettime_nsec_np(clock: u32) -> u64;
    #[cfg(not(target_vendor = "apple"))]
    fn clock_gettime(clock: i32, now: &mut Time) -> i32;
}

pub(super) fn now() -> u64 {
    #[cfg(target_vendor = "apple")]
    // SAFETY: CLOCK_UPTIME_RAW is the engine.c uptime clock.
    unsafe {
        clock_gettime_nsec_np(8) / 1000
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        let mut time = Time::default();
        // SAFETY: The Linux comparison uses CLOCK_MONOTONIC and a writable timespec.
        unsafe { clock_gettime(1, &mut time) };
        time.seconds as u64 * 1_000_000 + time.nanos as u64 / 1000
    }
}

pub(super) fn retry_delay() {
    // SAFETY: The original queue backoff is 5 ms without the engine lock.
    unsafe { usleep(5000) };
}

// The decoder and FIFO are too large for the worker's stack.
pub(super) struct Storage(NonNull<Parser>);
impl Storage {
    pub fn new() -> Option<Self> {
        // SAFETY: Parser contains the integer/bool decoder, zeroable job and
        // FIFO storage. calloc aligns all fields and initializes all FIFO bytes.
        let raw = unsafe { calloc(1, size_of::<Parser>()) };
        let mut storage = Self(NonNull::new(raw.cast())?);
        storage.decoder.config.slots = 1;
        storage.decoder.config.max_level_idc = 186;
        storage.decoder.need_irap = 1;
        storage.decoder.sequence_start = 1;
        Some(storage)
    }
}
impl Deref for Storage {
    type Target = Parser;
    fn deref(&self) -> &Parser {
        // SAFETY: Sole ownership of the live allocation follows this handle.
        unsafe { self.0.as_ref() }
    }
}
impl DerefMut for Storage {
    fn deref_mut(&mut self) -> &mut Parser {
        // SAFETY: The queue transfers the handle to exactly one feeder at a time.
        unsafe { self.0.as_mut() }
    }
}
impl Drop for Storage {
    fn drop(&mut self) {
        // SAFETY: Parser has no destructor or external owners.
        unsafe { free(self.0.as_ptr().cast()) };
    }
}

pub(crate) struct Engine {
    pub(super) client: Client,
    pub(super) kernel: Connection,
    lock: UnsafeCell<Mutex>,
    change: UnsafeCell<Condition>,
    queue: UnsafeCell<Queue>,
}

pub(super) struct Guard<'a> {
    engine: &'a Engine,
}

impl Engine {
    pub(super) fn lock(&self) -> Guard<'_> {
        // SAFETY: Both the native lock and queue remain pinned through the
        // last handle. Only a live guard can access queue contents.
        assert_eq!(unsafe { pthread_mutex_lock(self.lock.get()) }, 0);
        Guard { engine: self }
    }
}

impl Deref for Guard<'_> {
    type Target = Queue;
    fn deref(&self) -> &Queue {
        // SAFETY: The guard holds the lock and is borrowed through the access.
        unsafe { &*self.engine.queue.get() }
    }
}
impl DerefMut for Guard<'_> {
    fn deref_mut(&mut self) -> &mut Queue {
        // SAFETY: No other guard may reach the queue during this exclusive borrow.
        unsafe { &mut *self.engine.queue.get() }
    }
}

impl Guard<'_> {
    pub fn wait(&mut self) {
        // SAFETY: No queue borrow can span this exclusive call. pthreads
        // releases and reacquires this engine's mutex around the wait.
        unsafe { pthread_cond_wait(self.engine.change.get(), self.engine.lock.get()) };
    }
    pub fn notify(&self) {
        // SAFETY: The condition variable is live and belongs to this queue.
        unsafe { pthread_cond_broadcast(self.engine.change.get()) };
    }
    pub fn outside<T>(&mut self, f: impl FnOnce() -> T) -> T {
        // Restore the lock even if a host-side callback unwinds.
        struct Relock<'a>(&'a Engine);
        impl Drop for Relock<'_> {
            fn drop(&mut self) {
                // SAFETY: An engine handle pins the mutex throughout the callback.
                assert_eq!(unsafe { pthread_mutex_lock(self.0.lock.get()) }, 0);
            }
        }
        let _relock = Relock(self.engine);
        // SAFETY: No reference into the queue survives the exclusive guard borrow.
        unsafe { pthread_mutex_unlock(self.engine.lock.get()) };
        f()
    }
    pub fn on_worker(&self) -> bool {
        // SAFETY: The worker registers itself under this lock and clears its
        // identity before returning. Never pass an uninitialized pthread_t.
        self.worker_id
            .is_some_and(|id| unsafe { pthread_equal(pthread_self(), id.0) != 0 })
    }
}
impl Drop for Guard<'_> {
    fn drop(&mut self) {
        // SAFETY: This guard owns the mutex on the current thread.
        unsafe { pthread_mutex_unlock(self.engine.lock.get()) };
    }
}

#[derive(Clone, Copy)]
pub(super) struct WorkerId(Thread);

struct Handle(NonNull<Engine>);

impl Handle {
    fn new(client: Client, kernel: Connection, queue: Queue) -> Option<Self> {
        // SAFETY: Allocate aligned, stable storage. Initialize the Rust fields
        // before publication, and the pthread objects at their final addresses.
        let raw = unsafe { calloc(1, size_of::<Engine>()) };
        let mut handle = Self(NonNull::new(raw.cast())?);
        // SAFETY: No handle can escape before both native initializations.
        unsafe {
            handle.0.as_ptr().write(Engine {
                client,
                kernel,
                lock: UnsafeCell::new([0; 8]),
                change: UnsafeCell::new([0; 6]),
                queue: UnsafeCell::new(queue),
            });
            let engine = handle.0.as_mut();
            let lock_ok = pthread_mutex_init(engine.lock.get(), null()) == 0;
            if !lock_ok || pthread_cond_init(engine.change.get(), null()) != 0 {
                if lock_ok {
                    pthread_mutex_destroy(engine.lock.get());
                }
                let raw = handle.into_raw().as_ptr();
                raw.drop_in_place();
                free(raw.cast());
                return None;
            }
        }
        Some(handle)
    }
    fn into_raw(self) -> NonNull<Engine> {
        ManuallyDrop::new(self).0
    }
    /// # Safety
    /// Supply a live owner or worker reference until the increment completes.
    unsafe fn retain(raw: NonNull<Engine>) -> Self {
        let handle = Self(raw);
        handle.lock().references += 1;
        handle
    }
    fn start(&self) -> bool {
        let mut attrs = [0; 8];
        // SAFETY: The stack reservation fits pthread_attr_t. All attribute
        // calls complete before this variable goes out of scope.
        if unsafe { pthread_attr_init(&mut attrs) } != 0 {
            return false;
        }
        // SAFETY: Attributes are initialized. Darwin's detached and user-initiated
        // values and Linux's detached value are checked alongside engine.h.
        unsafe {
            #[cfg(target_vendor = "apple")]
            {
                pthread_attr_setdetachstate(&mut attrs, 2);
                pthread_attr_set_qos_class_np(&mut attrs, 0x19, 0);
            }
            #[cfg(not(target_vendor = "apple"))]
            pthread_attr_setdetachstate(&mut attrs, 1);
        }
        // SAFETY: The owner's handle stays live. Transfer an additional
        // reference to the detached worker before it can observe the queue.
        let worker = unsafe { Self::retain(self.0) };
        let raw = worker.into_raw();
        let mut thread = Thread::default();
        // SAFETY: The thread receives only the retained engine, whose queue
        // and all reference counts are protected by its pinned mutex. No
        // other thread runs software callbacks or owns the replay list.
        let result = unsafe { pthread_create(&mut thread, &attrs, work, raw.as_ptr().cast()) };
        // SAFETY: pthread_create copied the attributes before returning.
        unsafe { pthread_attr_destroy(&mut attrs) };
        if result != 0 {
            // No thread started to consume the transferred reference.
            drop(Self(raw));
        }
        result == 0
    }
}

impl Deref for Handle {
    type Target = Engine;
    fn deref(&self) -> &Engine {
        // SAFETY: This reference keeps the pinned allocation live.
        unsafe { self.0.as_ref() }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let mut q = self.lock();
        q.references -= 1;
        q.notify();
        if q.references != 0 {
            return;
        }
        q.session.close(&self.kernel);
        drop(q);
        // SAFETY: No owner, worker, caller or waiter remains. Destruction and
        // deallocation occur once, at the same address used during initialization.
        unsafe {
            pthread_cond_destroy(self.change.get());
            pthread_mutex_destroy(self.lock.get());
            self.0.as_ptr().drop_in_place();
            free(self.0.as_ptr().cast());
        }
    }
}

extern "C" fn work(raw: Object) -> Object {
    // SAFETY: pthread_create transfers exactly one retained handle to this entry.
    let owner = Handle(unsafe { NonNull::new_unchecked(raw.cast()) });
    #[cfg(target_vendor = "apple")]
    // SAFETY: This static name belongs to the running thread.
    unsafe {
        pthread_setname_np(c"io.github.cosmo.pectin.hevc".as_ptr())
    };
    // SAFETY: pthread_self gives the live worker identity.
    owner.run(WorkerId(unsafe { pthread_self() }));
    null_mut()
}

pub(crate) fn probe(data: &[u8]) -> Option<Info> {
    let mut parser = Storage::new()?;
    parser.feed_hvcc(data, &mut 0).ok()?;
    Some(parser.first_format()?.info)
}

pub(crate) fn available() -> bool {
    Connection::connect().is_some()
}

/// # Safety
/// The provider or copied callbacks must stay valid through destruction
/// and all nested emissions. Only emit may reenter from the worker. Transfer
/// the returned owner to destroy exactly once.
pub(crate) unsafe fn create(
    data: &[u8],
    destination: Destination,
    software: bool,
) -> Option<NonNull<Engine>> {
    let client = Client(destination);
    let (queue, kernel, format) = Queue::create(data, &client, software).ok()?;
    let owner = Handle::new(client, kernel, queue)?;
    if let Some(format) = format {
        let mut queue = owner.lock();
        let q = &mut *queue;
        let slots = &mut q.feed.as_mut().unwrap().storage.decoder.config.slots;
        q.session.open(&owner.kernel, format, slots).ok()?;
    }
    if !owner.start() {
        return None;
    }
    Some(owner.into_raw())
}

/// # Safety
/// Enter with a live engine. Transfer the token through one emit iff Ok is returned.
pub(crate) unsafe fn decode(
    raw: NonNull<Engine>,
    data: Option<&[u8]>,
    token: Object,
    shown: i64,
    flags: u32,
) -> Status {
    // SAFETY: The caller keeps the engine alive through entry. The handle
    // survives destruction from a nested emit.
    let engine = unsafe { Handle::retain(raw) };
    engine.decode(data, Token(token), shown, flags)
}

/// # Safety
/// Enter with a live engine. The caller serializes format changes.
pub(crate) unsafe fn parameters(raw: NonNull<Engine>, data: &[u8]) -> Status {
    // SAFETY: The handle keeps the engine alive throughout the update.
    unsafe { Handle::retain(raw) }.parameters(data)
}

/// # Safety
/// Supply a live engine through entry.
pub(crate) unsafe fn finish(raw: NonNull<Engine>) {
    // SAFETY: The handle keeps the queue alive through the drain.
    unsafe { Handle::retain(raw) }.finish();
}

/// # Safety
/// Supply a live engine through entry.
pub(crate) unsafe fn in_software(raw: NonNull<Engine>) -> bool {
    // SAFETY: The owner is still live while the handle is acquired.
    let engine = unsafe { Handle::retain(raw) };
    engine.lock().soft
}

/// # Safety
/// Transfer the sole owner reference exactly once and do not start new calls
/// after destruction. Outstanding calls and the worker hold their own references.
pub(crate) unsafe fn destroy(raw: NonNull<Engine>) {
    Handle(raw).destroy();
}

// The session comparison supplies an engine.h client in place of the provider.
#[cfg(test)]
mod comparison {
    use super::*;
    use crate::ffi::input;
    use crate::native_client::Client as NativeClient;

    impl Client {
        pub(in crate::engine) fn note(&self, what: &CStr, value: i32) {
            // SAFETY: engine.h permits notes on either thread, even under lock.
            unsafe { (self.0.note)(what.as_ptr(), value) }
        }

        pub(super) unsafe fn start_software(&self, first: *const Kept) -> *mut Session {
            // SAFETY: The caller lends the header and snapshot throughout open.
            unsafe { (self.0.software_open)(self.0.context, first.cast()) }
        }

        pub(super) unsafe fn copy_frame(&self, token: &Token, picture: &Sand, range: u32) -> Image {
            // SAFETY: The worker holds both token and completed frame until return.
            Image(unsafe { (self.0.take)(self.0.context, token.0, picture, range) })
        }

        pub(in crate::engine) fn emit(&self, job: Job) {
            // SAFETY: The job transfers its one token and owned image after unlocking.
            unsafe {
                (self.0.emit)(
                    self.0.context,
                    job.token.0,
                    job.status,
                    job.taken.0,
                    job.asynchronous,
                )
            };
        }
    }

    impl Software {
        pub fn give(&mut self, k: &Held, hidden: bool, reset: bool) {
            let client = &self.client.0;
            // SAFETY: The worker lends this session and retained sample to the script.
            unsafe {
                (client.software_give)(self.session.as_ptr(), k.address().cast(), hidden, reset)
            };
        }

        pub fn take(&mut self, k: &Held, status: &mut Status) -> Image {
            let client = &self.client.0;
            // SAFETY: The callback returns a valid status and transfers the image.
            Image(unsafe {
                (client.software_take)(
                    client.context,
                    self.session.as_ptr(),
                    k.address().cast(),
                    status,
                )
            })
        }
    }

    impl Drop for Software {
        fn drop(&mut self) {
            // SAFETY: The scripted session belongs exclusively to this worker.
            unsafe { (self.client.0.software_close)(self.session.as_ptr()) }
        }
    }

    /// # Safety
    /// Lend the hvcC bytes immutably and a disjoint writable result on success.
    // SAFETY: engine.h leaves the result untouched when no usable SPS exists.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mhe_probe(data: *const u8, size: usize, info: *mut Info) -> Status {
        // SAFETY: The header is live until the probe returns.
        let Some(found) = (unsafe { input(data, size) }).and_then(probe) else {
            return Status::Unsupported;
        };
        // SAFETY: The client provides this exclusive output slot on success.
        unsafe { info.write(found) };
        Status::Ok
    }

    // SAFETY: engine.h takes no arguments and opens a temporary owned connection.
    #[unsafe(no_mangle)]
    extern "C" fn mhe_available() -> bool {
        available()
    }

    /// # Safety
    /// Supply an immutable header, exclusive output and callbacks as for create.
    unsafe fn start(
        data: *const u8,
        size: usize,
        client: &NativeClient,
        out: *mut *mut Engine,
        software: bool,
    ) -> Status {
        // SAFETY: The caller lends the header and keeps the copied client live
        // through destroy. Only success transfers the new owner to the caller.
        unsafe {
            let Some(data) = input(data, size) else {
                return Status::Unsupported;
            };
            let Some(owner) = create(data, *client, software) else {
                return Status::Unsupported;
            };
            out.write(owner.as_ptr());
        }
        Status::Ok
    }

    /// # Safety
    /// The engine.h caller satisfies start's header, callback and output contract.
    // SAFETY: This matches the engine.h hardware constructor.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mhe_create(
        data: *const u8,
        size: usize,
        client: &NativeClient,
        out: *mut *mut Engine,
    ) -> Status {
        // SAFETY: Forward the header, client and output unchanged.
        unsafe { start(data, size, client, out, false) }
    }

    /// # Safety
    /// As for mhe_create, including the synchronous test open in this call.
    // SAFETY: This matches the engine.h software-only constructor.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mhe_create_software(
        data: *const u8,
        size: usize,
        client: &NativeClient,
        out: *mut *mut Engine,
    ) -> Status {
        // SAFETY: Forward the header, client and output unchanged.
        unsafe { start(data, size, client, out, true) }
    }

    /// # Safety
    /// Lend the compressed bytes and a live engine. Transfer the token on MHE_OK.
    // SAFETY: This matches engine.h, including nested calls from emit.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mhe_decode(
        raw: NonNull<Engine>,
        data: *const u8,
        size: usize,
        token: Object,
        shown: i64,
        flags: u32,
    ) -> Status {
        // SAFETY: The caller lends the bytes for this call and keeps the engine live on entry.
        unsafe { decode(raw, input(data, size), token, shown, flags) }
    }

    /// # Safety
    /// Enter with a live engine and lend an immutable hvcC header.
    // SAFETY: The engine.h parameter update borrows no input after return.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mhe_parameters(
        raw: NonNull<Engine>,
        data: *const u8,
        size: usize,
    ) -> Status {
        // SAFETY: Both input lifetimes are guaranteed by the caller.
        unsafe { input(data, size).map_or(Status::Unsupported, |data| parameters(raw, data)) }
    }

    /// # Safety
    /// Supply a live engine through entry.
    // SAFETY: This is the engine.h drain operation, including nested emit.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mhe_finish(raw: NonNull<Engine>) {
        // SAFETY: The caller keeps the engine live through entry.
        unsafe { finish(raw) };
    }

    /// # Safety
    /// Supply a live engine through entry.
    // SAFETY: This is the current engine.h mode query.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mhe_in_software(raw: NonNull<Engine>) -> bool {
        // SAFETY: The caller keeps the engine live through entry.
        unsafe { in_software(raw) }
    }

    /// # Safety
    /// Transfer the sole owner of a previously created engine.
    // SAFETY: This matches the engine.h destructor.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn mhe_destroy(raw: NonNull<Engine>) {
        // SAFETY: The caller transfers the live reference returned by create.
        unsafe { destroy(raw) };
    }
}
