//! WindowServer frame logging and dyld image identities. Rust owns the
//! report session and serializes it separately from the counter producers.
use super::{Counters, Lock, now_ns, report, set_tracing, snprintf, tracing, with_frame};
use core::cell::Cell;
use core::ffi::{c_char, c_int, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr::null;

#[repr(C)]
pub(crate) struct Image {
    path: *const c_char,
    pub(crate) base: *const u8,
    symbol: *const c_char,
    address: *const c_void,
}

#[repr(C)]
struct Paths {
    flag: *const c_char,
    log: *const c_char,
    flags: c_int,
}

#[cfg(target_os = "macos")]
type Thread = *mut c_void;
#[cfg(not(target_os = "macos"))]
type Thread = usize;

#[repr(C)]
#[derive(Default)]
struct Time {
    seconds: i64,
    #[cfg(target_os = "macos")]
    micros: i32,
    #[cfg(not(target_os = "macos"))]
    micros: i64,
}

impl Time {
    fn as_micros(&self) -> u64 {
        (self.seconds as u64)
            .wrapping_mul(1_000_000)
            .wrapping_add(self.micros as u64)
    }
}

#[repr(C)]
#[derive(Default)]
struct Usage {
    user: Time,
    system: Time,
    _other: [u64; 14],
}

const _: () = {
    assert!(size_of::<Image>() == 32 && align_of::<Image>() == 8);
    assert!(offset_of!(Image, path) == 0 && offset_of!(Image, base) == 8);
    assert!(size_of::<Paths>() == 24 && offset_of!(Paths, flags) == 16);
    assert!(size_of::<Thread>() == 8);
    assert!(size_of::<Time>() == 16 && offset_of!(Time, micros) == 8);
    assert!(
        size_of::<Usage>() == 144 && align_of::<Usage>() == 8 && offset_of!(Usage, system) == 16
    );
};

// SAFETY: compiler_abi.c selects the diagnostics paths and verifies the
// SDK's rusage, stat and thread layouts. Non-Apple comparisons redirect
// dladdr in the same headers used by the shader cache.
unsafe extern "C" {
    static pectin_frame_paths: Option<&'static Paths>;
    #[cfg(target_vendor = "apple")]
    fn dladdr(address: *const c_void, image: *mut Image) -> c_int;
    #[cfg(not(target_vendor = "apple"))]
    static pectin_shader_dladdr: unsafe extern "C" fn(*const c_void, *mut Image) -> c_int;
    #[cfg_attr(
        all(target_os = "macos", target_arch = "x86_64"),
        link_name = "stat$INODE64"
    )]
    #[cfg_attr(target_env = "gnu", link_name = "stat64")]
    fn stat(path: *const c_char, status: *mut c_void) -> c_int;
    #[cfg_attr(target_env = "gnu", link_name = "open64")]
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
    fn getpid() -> c_int;
    fn close(fd: c_int) -> c_int;
    fn write(fd: c_int, bytes: *const c_void, length: usize) -> isize;
    fn getrusage(who: c_int, out: *mut Usage) -> c_int;
    fn pthread_self() -> Thread;
    fn pthread_equal(a: Thread, b: Thread) -> c_int;
}

pub(crate) fn image(address: *const c_void) -> Option<Image> {
    let mut info = Image {
        path: null(),
        base: null(),
        symbol: null(),
        address: null(),
    };
    // SAFETY: dladdr only looks up the address. The caller is responsible
    // for keeping the image loaded while reading its path or header.
    unsafe {
        #[cfg(not(target_vendor = "apple"))]
        let dladdr = pectin_shader_dladdr;
        (dladdr(address, &raw mut info) != 0).then_some(info)
    }
}

fn thread_ns() -> u64 {
    #[cfg(target_os = "macos")]
    {
        const CLOCK_THREAD_CPUTIME_ID: c_int = 16;
        // SAFETY: Darwin returns this thread's CPU clock in nanoseconds.
        unsafe { super::clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) }
    }
    #[cfg(not(target_os = "macos"))]
    {
        const CLOCK_THREAD_CPUTIME_ID: c_int = 3;
        let [sec, nsec] = super::clock_time(CLOCK_THREAD_CPUTIME_ID);
        (sec as u64)
            .wrapping_mul(1_000_000_000)
            .wrapping_add(nsec as u64)
    }
}

struct Output<'a> {
    paths: &'static Paths,
    previous: &'a Cell<Thread>,
}

impl report::Output for Output<'_> {
    fn enabled(&self) -> bool {
        let mut storage = MaybeUninit::<[u64; 18]>::uninit();
        // SAFETY: The flag name is static. The SDK checks the storage bound.
        unsafe { stat(self.paths.flag, storage.as_mut_ptr().cast()) == 0 }
    }

    fn open(&self) -> i32 {
        // SAFETY: The path is static. O_CREAT takes a promoted int argument.
        let fd = unsafe { open(self.paths.log, self.paths.flags, 0o644_i32) };
        if fd < 0 {
            return fd;
        }
        let info = image(Self::open as *const c_void);
        let path = info.as_ref().map_or(null(), |image| image.path);
        let base = info.as_ref().map_or(null(), |image| image.base);
        let path = if path.is_null() { c"?".as_ptr() } else { path };
        let mut header = [0_u8; 256];
        // SAFETY: The loaded image owns its path throughout this call. The
        // format accepts an int, a terminated string and a void pointer.
        let len = unsafe {
            snprintf(
                header.as_mut_ptr().cast(),
                header.len(),
                c"# perf_frames pid=%d image=%s base=%p (us; k: n/us(gpu us))\n".as_ptr(),
                getpid(),
                path,
                base.cast::<c_void>(),
            )
        };
        if len > 0 && (len as usize) < header.len() {
            self.write(fd, &header[..len as usize]);
        }
        fd
    }

    fn close(&self, fd: i32) {
        // SAFETY: Only this report session owns the descriptor.
        unsafe { close(fd) };
    }

    fn write(&self, fd: i32, bytes: &[u8]) {
        // SAFETY: The descriptor stays open for the synchronous write.
        unsafe { write(fd, bytes.as_ptr().cast(), bytes.len()) };
    }

    fn sample(&self, compare_thread: bool) -> (report::Times, bool) {
        let wall = now_ns() / 1000;
        let thread = thread_ns() / 1000;
        let mut usage = Usage::default();
        const RUSAGE_SELF: c_int = 0;
        // SAFETY: getrusage fills this exclusive slot. The report lock
        // serializes the saved identity and the associated CPU times.
        let same = unsafe {
            getrusage(RUSAGE_SELF, &raw mut usage);
            let same = compare_thread && pthread_equal(self.previous.get(), pthread_self()) != 0;
            self.previous.set(pthread_self());
            same
        };
        let sample = report::Times {
            wall,
            thread,
            user: usage.user.as_micros(),
            system: usage.system.as_micros(),
        };
        (sample, same)
    }

    fn offset(&self, address: usize) -> usize {
        match image(address as *const c_void) {
            Some(info) if !info.base.is_null() => address.wrapping_sub(info.base as usize),
            _ => address,
        }
    }

    fn tracing(&self) -> bool {
        tracing()
    }

    fn set_tracing(&self, enabled: bool) {
        set_tracing(enabled);
    }

    fn drain_trace(&self, out: &mut [u8]) -> usize {
        with_frame(|frame| {
            let bytes = frame.trace.take(out.len());
            out[..bytes.len()].copy_from_slice(bytes);
            bytes.len()
        })
    }
}

pub(super) fn record(counters: &Counters) {
    // SAFETY: The compiler provides immutable paths for diagnostics builds
    // and a null pointer for release builds.
    let Some(paths) = (unsafe { pectin_frame_paths }) else {
        return;
    };
    // Producers can still record while the OS samples clocks or writes.
    Lock::Report.with(|| {
        static mut SESSION: report::Session = report::Session::new();
        #[cfg(target_os = "macos")]
        static mut PREVIOUS: Cell<Thread> = Cell::new(core::ptr::null_mut());
        #[cfg(not(target_os = "macos"))]
        static mut PREVIOUS: Cell<Thread> = Cell::new(0);
        let previous = &raw const PREVIOUS;
        let session = &raw mut SESSION;
        // SAFETY: Only this critical section accesses either static. The
        // report consumer never re-enters this lock or retains either loan.
        unsafe {
            (*session).record(
                counters,
                &Output {
                    paths,
                    previous: &*previous,
                },
            )
        };
    });
}
