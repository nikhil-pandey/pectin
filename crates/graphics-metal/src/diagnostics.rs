//! Desktop logging policy from graphics/metal/diagnostics.h at 2fb17044.
#![forbid(unsafe_code)]

use core::ffi::CStr;
use core::sync::atomic::{AtomicI8, AtomicI32, AtomicU32, Ordering::Relaxed};

pub(crate) trait Host {
    fn program(&self) -> Option<&CStr>;
    fn requested(&self, key: &CStr) -> bool;
    fn open(&self, path: &CStr, flags: i32, mode: i32) -> i32;
    fn close(&self, fd: i32);
    fn write(&self, fd: i32, bytes: &[u8]);
}

pub(crate) struct Log {
    path: &'static CStr,
    fd: AtomicI32,
    remaining: AtomicU32,
    flags: i32,
    mode: i32,
    capacity: usize,
    prefix: bool,
}

impl Log {
    const fn new(path: &'static CStr, limit: u32, mode: i32, prefix: bool) -> Self {
        Self {
            path,
            fd: AtomicI32::new(-1),
            remaining: AtomicU32::new(limit),
            // Darwin O_WRONLY | O_CREAT with O_APPEND or O_TRUNC.
            flags: if prefix { 0x209 } else { 0x601 },
            mode,
            capacity: if prefix { 256 } else { 240 },
            prefix,
        }
    }

    pub(crate) fn available(&self) -> bool {
        self.remaining.load(Relaxed) != 0
    }

    fn descriptor(&self, host: &impl Host) -> Option<i32> {
        let current = self.fd.load(Relaxed);
        if current >= 0 {
            return Some(current);
        }
        let opened = host.open(self.path, self.flags, self.mode);
        if opened < 0 {
            return None;
        }
        // Keep the first descriptor for the life of the process. A concurrent
        // first write can race the open but must not leak its extra descriptor.
        match self.fd.compare_exchange(-1, opened, Relaxed, Relaxed) {
            Ok(_) => Some(opened),
            Err(fd) => {
                host.close(opened);
                Some(fd)
            }
        }
    }

    pub(crate) fn record(&self, host: &impl Host, message: &CStr) {
        if !self.available() {
            return;
        }
        let Some(fd) = self.descriptor(host) else {
            return;
        };
        if self
            .remaining
            .try_update(Relaxed, Relaxed, |n| n.checked_sub(1))
            .is_err()
        {
            return;
        }

        // Mirror snprintf on bytes, including partial multibyte characters.
        // The two prefixed files include the trailing NUL only on truncation.
        let mut line = [0; 256];
        let mut used = 0;
        let mut append = |bytes: &[u8]| {
            let count = bytes.len().min(self.capacity - used);
            line[used..used + count].copy_from_slice(&bytes[..count]);
            used += count;
        };
        if self.prefix {
            append(b"[");
            append(host.program().unwrap_or(c"?").to_bytes());
            append(b"] ");
        }
        append(message.to_bytes());
        append(b"\n");
        if used == self.capacity {
            line[used - 1] = 0;
            if !self.prefix {
                used -= 1;
            }
        }
        host.write(fd, &line[..used]);
    }
}

pub(crate) struct Logs {
    pub(crate) compositor: Log,
    pub(crate) shell: Log,
    pub(crate) stub: Log,
    shell_enabled: AtomicI8,
    frame_enabled: AtomicI8,
}

fn enabled(cache: &AtomicI8, read: impl FnOnce() -> bool) -> bool {
    let value = cache.load(Relaxed);
    if value >= 0 {
        return value != 0;
    }
    let requested = i8::from(read());
    cache
        .compare_exchange(-1, requested, Relaxed, Relaxed)
        .map_or_else(|v| v, |_| requested)
        != 0
}

fn shell_process(name: Option<&CStr>) -> bool {
    name.is_some_and(|s| s == c"Dock" || s.to_bytes().starts_with(b"Wallpaper"))
}

impl Logs {
    pub(crate) const fn new() -> Self {
        Self {
            compositor: Log::new(c"/private/tmp/pectin_ws_mtl.log", 260, 0o644, false),
            shell: Log::new(c"/private/tmp/pectin_dock_wall.log", 80, 0o644, true),
            stub: Log::new(c"/private/tmp/pectin_stubs.log", 120, 0o666, true),
            shell_enabled: AtomicI8::new(-1),
            frame_enabled: AtomicI8::new(-1),
        }
    }

    pub(crate) fn shell_trace(&self, host: &impl Host) -> bool {
        enabled(&self.shell_enabled, || shell_process(host.program())) && self.shell.available()
    }

    pub(crate) fn frame_trace(
        &self,
        host: &impl Host,
        window_server: bool,
        remaining: usize,
    ) -> bool {
        window_server
            && enabled(&self.frame_enabled, || host.requested(c"PECTIN_DESK_LOG"))
            && remaining > 256
    }
}

// A failed read or a longer mode never needs to borrow the input.
pub(crate) fn request_size(length: isize) -> Option<usize> {
    (4..=6).contains(&length).then_some(length as usize)
}

pub(crate) fn frame_written(remaining: usize, requested: i32) -> usize {
    (requested.max(0) as usize).min(remaining.saturating_sub(1))
}

pub(crate) fn request(text: &[u8]) -> u32 {
    match text {
        b"blur" | b"blur\n" => 1,
        b"shape" | b"shape\n" => 2,
        _ => 0,
    }
}

pub(crate) fn blur_consumer(target: u64, first: u64, second: u64) -> bool {
    target != 0 && (target == first || target == second)
}

#[cfg(test)]
mod tests;
