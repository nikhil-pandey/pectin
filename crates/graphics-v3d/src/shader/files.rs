//! Private shader cache files. Keep the opened descriptor across validation
//! and reads, and publish a temporary file only after a successful close.
#![allow(unsafe_code, reason = "libc file operations and SDK inode layouts")]

use core::ffi::{CStr, c_char, c_void};
use core::ptr::{NonNull, null};
use core::sync::atomic::{AtomicU32, Ordering};

#[repr(C)]
struct Options {
    cache: i32,
    read_flags: i32,
    create_flags: i32,
    directory_access: i32,
}

#[repr(C)]
#[derive(Default)]
struct Status {
    size: u64,
    owner: u32,
    mode: u32,
}

// Checked against sys/stat.h in mfv3d_shader_abi.c.
const FILE_TYPE: u32 = 0o170000;
const REGULAR: u32 = 0o100000;
const DIRECTORY: u32 = 0o040000;

const _: () = {
    assert!(size_of::<Options>() == 16);
    assert!(size_of::<Status>() == 16);
    assert!(size_of::<Metadata>() == 24);
};

impl Status {
    fn private(&self, kind: u32) -> bool {
        // SAFETY: geteuid takes no arguments and returns the effective uid.
        self.mode & FILE_TYPE == kind
            && self.owner == unsafe { geteuid() }
            && self.mode & 0o077 == 0
    }
}

// SAFETY: unistd.h, fcntl.h, stdio.h and mfv3d_shader_abi.c. The SDK owns
// the stat and DIR layouts. No libc call retains the supplied buffers.
unsafe extern "C" {
    static pectin_shader_file_options: Options;
    fn confstr(key: i32, path: *mut u8, capacity: usize) -> usize;
    fn pectin_shader_mkdir(path: *const c_char) -> bool;
    fn pectin_shader_stat(path: *const c_char, fd: i32, out: *mut Status) -> bool;
    fn access(path: *const c_char, mode: i32) -> i32;
    fn geteuid() -> u32;
    fn getpid() -> i32;
    fn snprintf(out: *mut c_char, capacity: usize, format: *const c_char, ...) -> i32;
    fn open(path: *const c_char, flags: i32, ...) -> i32;
    fn pread(fd: i32, dst: *mut u8, size: usize, offset: i64) -> isize;
    fn futimes(fd: i32, times: *const c_void) -> i32;
    fn write(fd: i32, data: *const c_void, size: usize) -> isize;
    fn close(fd: i32) -> i32;
    fn rename(from: *const c_char, to: *const c_char) -> i32;
    fn unlink(path: *const c_char) -> i32;
    fn pectin_shader_opendir(path: *const c_char) -> *mut c_void;
    fn pectin_shader_closedir(dir: *mut c_void);
    fn pectin_shader_next(
        dir: *mut c_void,
        metadata: *mut Metadata,
        mode: *mut u32,
    ) -> *const c_char;
    fn pectin_shader_unlink(dir: *mut c_void, name: *const c_char) -> bool;
}

pub(super) fn user_cache(path: &mut [u8]) -> usize {
    // SAFETY: confstr is bounded by the supplied capacity, including the NUL.
    unsafe {
        confstr(
            pectin_shader_file_options.cache,
            path.as_mut_ptr(),
            path.len(),
        )
    }
}

pub(super) fn private_directory(dir: &CStr, create: bool) -> bool {
    let path = dir.as_ptr();
    let mut status = Status::default();
    // SAFETY: The terminated path is live for all three calls. A path
    // selects lstat without following a link. The descriptor is unused.
    unsafe {
        (!create || pectin_shader_mkdir(path))
            && pectin_shader_stat(path, -1, &mut status)
            && status.private(DIRECTORY)
            && (!create || access(path, pectin_shader_file_options.directory_access) == 0)
    }
}

pub(super) struct File {
    fd: i32,
    pub size: u64,
}

impl File {
    pub fn open(path: &CStr) -> Option<Self> {
        // SAFETY: The terminated path is live and the SDK read flags never
        // create a file. O_NOFOLLOW also rejects a symlink at the last step.
        let fd = unsafe { open(path.as_ptr(), pectin_shader_file_options.read_flags) };
        if fd < 0 {
            return None;
        }
        let mut file = Self { fd, size: 0 };
        let mut status = Status::default();
        // SAFETY: A null path selects fstat on the live descriptor. File
        // closes it on every exit, including rejected cache entries.
        if !unsafe { pectin_shader_stat(null(), fd, &mut status) } || !status.private(REGULAR) {
            return None;
        }
        file.size = status.size;
        Some(file)
    }

    pub fn read(&self, dst: &mut [u8], offset: usize) -> bool {
        // SAFETY: pread can only write the provided range of the live slice.
        unsafe { pread(self.fd, dst.as_mut_ptr(), dst.len(), offset as i64) == dst.len() as isize }
    }

    pub fn touch(&self) {
        // SAFETY: A null times array uses the current time for both timestamps.
        unsafe { futimes(self.fd, core::ptr::null()) };
    }

    pub fn write(path: &CStr, header: &[u8], data: &[u8]) -> bool {
        static SERIAL: AtomicU32 = AtomicU32::new(0);
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let mut tmp = [0; 1100];
        // SAFETY: The format takes a terminated path, int PID and unsigned
        // serial. The fixed output buffer has space for the terminating NUL.
        let len = unsafe {
            snprintf(
                tmp.as_mut_ptr(),
                tmp.len(),
                c"%s.%d.%u.tmp".as_ptr(),
                path.as_ptr(),
                getpid(),
                serial,
            )
        };
        if len < 0 || len as usize >= tmp.len() {
            return false;
        }
        let name = tmp.as_ptr();
        // SAFETY: The temporary name lives through rename or unlink. The
        // exclusive create takes an int mode after default promotion.
        let fd = unsafe { open(name, pectin_shader_file_options.create_flags, 0o600_i32) };
        if fd < 0 {
            return false;
        }
        // SAFETY: Both slices stay readable through their writes. Close the
        // owned fd once, including after a short write, before publication.
        unsafe {
            let written = write(fd, header.as_ptr().cast(), header.len()) == header.len() as isize
                && write(fd, data.as_ptr().cast(), data.len()) == data.len() as isize;
            if close(fd) != 0 || !written || rename(name, path.as_ptr()) != 0 {
                unlink(name);
                return false;
            }
        }
        true
    }
}

impl Drop for File {
    fn drop(&mut self) {
        // SAFETY: The descriptor belongs to this File alone.
        unsafe { close(self.fd) };
    }
}

pub(super) struct Directory(NonNull<c_void>);

#[derive(Default, Copy, Clone)]
#[repr(C)]
pub(super) struct Metadata {
    pub size: u64,
    pub seconds: i64,
    pub nanos: i64,
}

impl Directory {
    pub fn open(path: &CStr) -> Option<Self> {
        // SAFETY: The NUL-terminated path remains live until opendir returns.
        NonNull::new(unsafe { pectin_shader_opendir(path.as_ptr()) }).map(Self)
    }

    pub fn next(&mut self) -> Option<(&CStr, Metadata)> {
        loop {
            let mut metadata = Metadata::default();
            let mut mode = 0;
            // SAFETY: The directory is open and each output belongs to this call.
            // A failed no-follow stat produces mode zero, distinct from a regular file.
            let name = unsafe { pectin_shader_next(self.0.as_ptr(), &mut metadata, &mut mode) };
            if name.is_null() {
                return None;
            }
            if mode & FILE_TYPE == REGULAR {
                // SAFETY: The borrow keeps the readdir name live until next or close.
                return Some((unsafe { CStr::from_ptr(name) }, metadata));
            }
        }
    }

    pub fn unlink(&self, name: &CStr) -> bool {
        // SAFETY: Both the DIR handle and name remain valid for unlinkat.
        unsafe { pectin_shader_unlink(self.0.as_ptr(), name.as_ptr()) }
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        // SAFETY: The DIR has one owner and no outstanding readdir results.
        unsafe { pectin_shader_closedir(self.0.as_ptr()) };
    }
}
