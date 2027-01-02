//! Private shader cache files. Keep the opened descriptor across validation
//! and reads, and publish a temporary file only after a successful close.
#![allow(unsafe_code, reason = "libc file operations and SDK inode layouts")]

use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;
use core::sync::atomic::{AtomicU32, Ordering};

#[repr(C)]
struct Options {
    cache: i32,
    read_flags: i32,
    create_flags: i32,
    directory_access: i32,
    no_follow: i32,
    mode: usize,
    owner: usize,
    size: usize,
    seconds: usize,
    nanos: usize,
    name: usize,
}

#[cfg(target_vendor = "apple")]
type Mode = u16;
#[cfg(not(target_vendor = "apple"))]
type Mode = u32;

struct Status {
    metadata: Metadata,
    owner: u32,
    mode: u32,
}

// Checked against errno.h and sys/stat.h in mfv3d_shader_abi.c.
const ENOENT: i32 = 2;
const EEXIST: i32 = 17;
const FILE_TYPE: u32 = 0o170000;
const REGULAR: u32 = 0o100000;
const DIRECTORY: u32 = 0o040000;

const _: () = {
    assert!(size_of::<Options>() == 72 && offset_of!(Options, no_follow) == 16);
    assert!(offset_of!(Options, mode) == 24 && offset_of!(Options, name) == 64);
};

impl Status {
    /// # Safety
    /// Call lstat, fstat or fstatat on the supplied output and return its result.
    unsafe fn read(fetch: impl FnOnce(*mut c_void) -> i32) -> Option<Self> {
        let mut storage = MaybeUninit::<[u64; 18]>::uninit();
        if fetch(storage.as_mut_ptr().cast()) != 0 {
            return None;
        }
        let base = storage.as_ptr().cast::<u8>();
        // SAFETY: Only a successful stat supplies these fields. The SDK
        // checks their widths, bounds and containing alignment. Read no
        // padding or private data, and keep the original off_t conversion.
        unsafe {
            let fields = &pectin_shader_file_options;
            let mode = base.add(fields.mode).cast::<Mode>().read_unaligned();
            #[cfg(target_vendor = "apple")]
            let mode = u32::from(mode);
            Some(Self {
                mode,
                owner: base.add(fields.owner).cast::<u32>().read_unaligned(),
                metadata: Metadata {
                    size: base.add(fields.size).cast::<i64>().read_unaligned() as u64,
                    seconds: base.add(fields.seconds).cast::<i64>().read_unaligned(),
                    nanos: base.add(fields.nanos).cast::<i64>().read_unaligned(),
                },
            })
        }
    }

    fn private(&self, kind: u32) -> bool {
        // SAFETY: geteuid takes no arguments and returns the effective uid.
        self.mode & FILE_TYPE == kind
            && self.owner == unsafe { geteuid() }
            && self.mode & 0o077 == 0
    }
}

// SAFETY: unistd.h, fcntl.h, stdio.h, sys/stat.h and dirent.h. Darwin x86_64
// selects the INODE64 symbols. The Linux comparison uses large-file glibc.
// The native SDK checks the matching field widths and supplies all offsets.
unsafe extern "C" {
    static pectin_shader_file_options: Options;
    fn confstr(key: i32, path: *mut u8, capacity: usize) -> usize;
    fn mkdir(path: *const c_char, mode: Mode) -> i32;
    #[cfg_attr(
        all(target_os = "macos", target_arch = "x86_64"),
        link_name = "lstat$INODE64"
    )]
    #[cfg_attr(target_env = "gnu", link_name = "lstat64")]
    fn lstat(path: *const c_char, out: *mut c_void) -> i32;
    #[cfg_attr(
        all(target_os = "macos", target_arch = "x86_64"),
        link_name = "fstat$INODE64"
    )]
    #[cfg_attr(target_env = "gnu", link_name = "fstat64")]
    fn fstat(fd: i32, out: *mut c_void) -> i32;
    #[cfg_attr(
        all(target_os = "macos", target_arch = "x86_64"),
        link_name = "fstatat$INODE64"
    )]
    #[cfg_attr(target_env = "gnu", link_name = "fstatat64")]
    fn fstatat(fd: i32, name: *const c_char, out: *mut c_void, flags: i32) -> i32;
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
    #[cfg_attr(
        all(target_os = "macos", target_arch = "x86_64"),
        link_name = "opendir$INODE64"
    )]
    fn opendir(path: *const c_char) -> *mut c_void;
    #[cfg_attr(
        all(target_os = "macos", target_arch = "x86_64"),
        link_name = "readdir$INODE64"
    )]
    #[cfg_attr(target_env = "gnu", link_name = "readdir64")]
    fn readdir(dir: *mut c_void) -> *const u8;
    fn closedir(dir: *mut c_void) -> i32;
    fn dirfd(dir: *mut c_void) -> i32;
    fn unlinkat(fd: i32, name: *const c_char, flags: i32) -> i32;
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
    // SAFETY: The path is terminated for all three calls. lstat inspects
    // the directory entry without following links. errno is thread-local.
    unsafe {
        if create && mkdir(path, 0o700) != 0 && *crate::device_ffi::errno_slot() != EEXIST {
            return false;
        }
        Status::read(|out| lstat(path, out)).is_some_and(|status| status.private(DIRECTORY))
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
        // SAFETY: The file owns this descriptor and closes it on every
        // exit, including a failed fstat or a rejected cache entry.
        let status = unsafe { Status::read(|out| fstat(fd, out)) }?;
        if !status.private(REGULAR) {
            return None;
        }
        file.size = status.metadata.size;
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
        NonNull::new(unsafe { opendir(path.as_ptr()) }).map(Self)
    }

    pub fn next(&mut self) -> Option<(&CStr, Metadata)> {
        loop {
            let dir = self.0.as_ptr();
            // SAFETY: The DIR is open. A returned entry holds a NUL-terminated
            // name at the SDK offset until the next read or close. The borrow
            // excludes both. A failed no-follow stat skips this entry.
            unsafe {
                let entry = readdir(dir);
                if entry.is_null() {
                    return None;
                }
                let options = &pectin_shader_file_options;
                let name = entry.add(options.name).cast();
                let status = Status::read(|out| fstatat(dirfd(dir), name, out, options.no_follow));
                if let Some(status) = status
                    && status.mode & FILE_TYPE == REGULAR
                {
                    return Some((CStr::from_ptr(name), status.metadata));
                }
            }
        }
    }

    pub fn unlink(&self, name: &CStr) -> bool {
        // SAFETY: Both the DIR handle and name remain valid for unlinkat.
        unsafe {
            unlinkat(dirfd(self.0.as_ptr()), name.as_ptr(), 0) == 0
                || *crate::device_ffi::errno_slot() == ENOENT
        }
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        // SAFETY: The DIR has one owner and no outstanding readdir results.
        unsafe { closedir(self.0.as_ptr()) };
    }
}
