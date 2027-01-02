//! Both invocations of tests/graphics/test_diagnostics.c at 2fb17044.
use super::*;
use core::cell::{Cell, RefCell};
use std::vec::Vec;

#[derive(Default)]
struct Process {
    trace: bool,
    deny: Cell<bool>,
    opens: Cell<u32>,
    writes: Cell<u32>,
    output: RefCell<Vec<u8>>,
}

impl Host for Process {
    fn program(&self) -> Option<&CStr> {
        Some(c"Dock")
    }

    fn requested(&self, key: &CStr) -> bool {
        assert_eq!(key, c"PECTIN_DESK_LOG");
        self.trace
    }

    fn open(&self, path: &CStr, flags: i32, mode: i32) -> i32 {
        assert!(path.to_bytes().starts_with(b"/private/tmp/"));
        assert!(matches!(flags, 0x601 | 0x209));
        assert!(matches!(mode, 0o644 | 0o666));
        self.opens.set(self.opens.get() + 1);
        if self.deny.get() { -1 } else { 7 }
    }

    fn close(&self, _: i32) {
        panic!("no concurrent opens");
    }

    fn write(&self, fd: i32, bytes: &[u8]) {
        assert_eq!(fd, 7);
        assert!(bytes.len() < 300);
        self.writes.set(self.writes.get() + 1);
        *self.output.borrow_mut() = bytes.to_vec();
    }
}

#[test]
fn desktop_logging() {
    let mode = |text: &[u8], length| request_size(length).map_or(0, |n| request(&text[..n]));
    assert_eq!(mode(b"shape", 5), 2);
    assert_eq!(mode(b"shape\n", 6), 2);
    assert_eq!(mode(b"shapes", 6), 0);
    assert_eq!(mode(b"", -1), 0);
    assert_eq!(mode(b"shape\nx", 7), 0);
    assert_eq!(mode(b"", 0), 0);
    assert_eq!(mode(b"blur", 4), 1);
    assert_eq!(mode(b"blur\n", 5), 1);
    assert_eq!(mode(b"blurred", 6), 0);
    assert_eq!(mode(b"blur ", 5), 0);
    assert!(!blur_consumer(0, 0, 0));
    assert!(blur_consumer(27, 27, 11));
    assert!(blur_consumer(27, 11, 27));
    assert!(!blur_consumer(27, 26, 28));

    const SIZE: usize = 49152;
    let mut calls = 0;
    let disabled = Process::default();
    let mut length = 0;
    if Logs::new().frame_trace(&disabled, true, SIZE) {
        calls += 1;
        length += frame_written(SIZE, 7);
    }
    assert_eq!(
        (length, calls, disabled.opens.get(), disabled.writes.get()),
        (0, 0, 0, 0)
    );

    assert!(!shell_process(None));
    assert!(!shell_process(Some(c"dock")));
    assert!(shell_process(Some(c"Dock")));
    assert!(shell_process(Some(c"WallpaperAgent")));

    let logs = Logs::new();
    let host = Process {
        trace: true,
        ..Process::default()
    };
    if logs.frame_trace(&host, false, SIZE) {
        calls += 1;
    }
    assert_eq!((calls, host.opens.get()), (0, 0));
    host.deny.set(true);
    if logs.shell_trace(&host) {
        logs.shell.record(&host, c"test");
    }
    assert_eq!(
        (
            host.opens.get(),
            host.writes.get(),
            logs.shell.remaining.load(Relaxed)
        ),
        (1, 0, 80)
    );
    host.deny.set(false);
    if logs.shell_trace(&host) {
        logs.shell.record(&host, c"test");
    }
    assert_eq!((host.opens.get(), host.writes.get()), (2, 1));
    assert_eq!(host.output.borrow().as_slice(), b"[Dock] test\n");
    for _ in 0..120 {
        if logs.shell_trace(&host) {
            calls += 1;
            let line = std::ffi::CString::new(std::format!("test {calls}")).unwrap();
            logs.shell.record(&host, &line);
        }
    }
    assert_eq!((calls, host.opens.get(), host.writes.get()), (79, 2, 80));

    let mut long = [b'a'; 512];
    long[511] = 0;
    let message = CStr::from_bytes_with_nul(&long).unwrap();
    logs.compositor.record(&host, message);
    assert_eq!(host.output.borrow().as_slice(), &[b'a'; 239]);
    logs.stub.record(&host, message);
    assert_eq!(host.output.borrow().len(), 256);
    assert_eq!(host.output.borrow()[255], 0);
    if logs.frame_trace(&host, true, SIZE) {
        length += frame_written(SIZE, 7);
    }
    assert_eq!(length, 7);
    length = SIZE - 257;
    if logs.frame_trace(&host, true, SIZE - length) {
        length += frame_written(SIZE - length, message.to_bytes().len() as i32);
    }
    assert_eq!(length, SIZE - 1);
    if logs.frame_trace(&host, true, SIZE - length) {
        calls += 1;
    }
    assert_eq!(calls, 79);
}
