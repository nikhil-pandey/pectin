//! Display mapping and publication workload from test_display.c.
use super::*;
use crate::display::Mode;
use core::cell::Cell;
use core::sync::atomic::{AtomicPtr, Ordering::Relaxed};

const RETRY: u32 = 0;
const CURRENT: u32 = 1;
const REPLACED: u32 = 2;
const PRIMARY: u32 = 0xfb00;
const FRONT: usize = 0;
const BACK: usize = 1;
const OTHER_FRONT: usize = 2;
const OTHER_BACK: usize = 3;

#[repr(C)]
#[derive(Default)]
struct Screen {
    index: u32,
    mode: Mode,
    cpu: [*mut u8; 2],
    handle: u32,
    address: u32,
    flip: i32,
    next_check: f64,
}
layout!(
    Screen,
    80,
    8,
    index = 0,
    mode = 8,
    cpu = 40,
    handle = 56,
    address = 60,
    flip = 64,
    next_check = 72
);

// SAFETY: These are the native publication helpers in native/display.h.
// fixed.c checks the enclosing Screen layout against PectinDisplay.
unsafe extern "C" {
    safe static pectin_test_refresh_display: unsafe extern "C" fn(&mut Screen, u32) -> u32;
    safe static pectin_test_display_back: unsafe extern "C" fn(&mut Screen, u32);
}

impl Screen {
    fn refresh(&mut self) -> u32 {
        // SAFETY: The runner owns this record and the client retains all
        // four mappings throughout the synchronous update.
        unsafe { pectin_test_refresh_display(self, 72) }
    }

    fn back(&mut self) {
        // SAFETY: The same client owns both mappings through publication.
        unsafe { pectin_test_display_back(self, 72) }
    }
}

#[derive(Default)]
struct Client {
    info: Cell<[u64; 6]>,
    gpu: Cell<[u64; 3]>,
    reads: Cell<u32>,
    calls: Cell<u32>,
    change_at: Cell<u32>,
    words: Cell<u32>,
    map_status: Cell<i32>,
    gpu_status: Cell<i32>,
    length: Cell<u64>,
    buffers: [*mut u8; 4],
    mapped: Cell<[bool; 4]>,
    current: Cell<[usize; 2]>,
    expected: Cell<u32>,
}

impl Client {
    fn field(&self, index: usize, value: u64) {
        let mut info = self.info.get();
        info[index] = value;
        self.info.set(info);
    }

    fn advance(&self) {
        self.field(0, self.info.get()[0] + 1);
    }

    fn check_mapped(&self, screen: &Screen) {
        for pointer in screen.cpu {
            for (buffer, mapped) in self.buffers.into_iter().zip(self.mapped.get()) {
                if pointer == buffer {
                    assert!(mapped);
                }
            }
        }
    }

    fn change_mode(&self, screen: &mut Screen) {
        self.advance();
        assert_eq!(screen.refresh(), REPLACED);
        assert_eq!(
            screen.cpu,
            [self.buffers[self.current.get()[0]], null_mut()]
        );
        self.check_mapped(screen);
        screen.back();
        assert_eq!(screen.cpu[1], self.buffers[self.current.get()[1]]);
        self.check_mapped(screen);
    }

    fn check_geometry(&self, screen: &mut Screen) {
        self.words.set(5);
        assert_eq!(screen.refresh(), RETRY);
        self.words.set(6);
        for i in 1..5 {
            let saved = self.info.get()[i];
            self.field(i, 0);
            assert_eq!(screen.refresh(), RETRY);
            self.field(i, 1 << 32);
            assert_eq!(screen.refresh(), RETRY);
            self.field(i, saved);
        }
        self.field(3, 399);
        assert_eq!(screen.refresh(), RETRY);
        self.field(3, 448);
        self.field(4, 3583);
        assert_eq!(screen.refresh(), RETRY);
        assert_eq!(self.calls.get(), 0);
        self.field(4, 3584);
        self.length.set(3583);
        assert_eq!(screen.refresh(), RETRY);
        assert!(screen.cpu[0].is_null());
        self.length.set(3584);
        self.map_status.set(-1);
        assert_eq!(screen.refresh(), RETRY);
        assert!(screen.cpu[0].is_null());
        self.map_status.set(0);
        assert_eq!(screen.refresh(), REPLACED);
        assert_eq!(
            (screen.cpu[0], screen.handle, screen.address),
            (self.buffers[FRONT], 42, 0x10000)
        );
        assert_eq!((screen.refresh(), self.calls.get()), (CURRENT, 3));
        for white in [200, 0] {
            self.field(5, white);
            assert_eq!((screen.refresh(), self.calls.get()), (CURRENT, 3));
            assert_eq!(screen.mode.white, u32::try_from(white).unwrap());
        }
        self.length.set(3583);
        screen.back();
        assert!(screen.cpu[1].is_null());
        self.length.set(4096);
        screen.back();
        screen.back();
        assert_eq!((screen.cpu[1], self.calls.get()), (self.buffers[BACK], 5));
        self.check_mapped(screen);
    }

    fn race(&self, screen: &mut Screen) {
        screen.flip = 1;
        self.advance();
        self.change_at.set(self.reads.get() + 2);
        assert_eq!(screen.refresh(), RETRY);
        assert_eq!(screen.cpu, [self.buffers[FRONT], self.buffers[BACK]]);
        assert_eq!(screen.flip, 1);
        self.check_mapped(screen);
        self.gpu_status.set(-1);
        assert_eq!(screen.refresh(), REPLACED);
        assert_eq!(screen.cpu, [self.buffers[FRONT], null_mut()]);
        assert_eq!((screen.handle, screen.address, screen.flip), (0, 0, 0));
        self.change_at.set(self.reads.get() + 1);
        screen.back();
        assert!(screen.cpu[1].is_null());
        self.check_mapped(screen);
        self.gpu_status.set(0);
        self.gpu.set([42, 0x10000, 3583]);
        assert_eq!(screen.refresh(), REPLACED);
        assert_eq!(screen.address, 0);
        self.field(1, 101);
        self.gpu.set([42, 0x10000, 4096]);
        assert_eq!(screen.refresh(), REPLACED);
        assert_ne!(screen.address, 0);
        assert_eq!(screen.mode.width, 101);
    }
}

static CLIENT: AtomicPtr<Client> = AtomicPtr::new(null_mut());

/// # Safety
/// Only the runner thread can call the IOKit substitutes. Finish the
/// borrow before the current synchronous native operation returns.
unsafe fn client<'a>() -> &'a Client {
    let pointer = CLIENT.load(Relaxed);
    assert!(!pointer.is_null());
    // SAFETY: The runner retains the client and all mappings until teardown.
    unsafe { &*pointer }
}

/// # Safety
/// Lend the display index, initialized word count and the corresponding
/// writable scalar output until return.
// SAFETY: The native adapter uses IOConnectCallScalarMethod's SDK prototype.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_display_query(
    _: u32,
    selector: u32,
    index: &u64,
    n: u32,
    output: *mut u64,
    count: &mut u32,
) -> i32 {
    // SAFETY: Native display queries are synchronous on the runner thread.
    let client = unsafe { client() };
    assert_eq!((n, *index), (1, u64::from(client.expected.get())));
    if selector == 9 {
        assert_eq!(*count, 6);
        client.reads.set(client.reads.get() + 1);
        if client.reads.get() == client.change_at.get() {
            client.advance();
        }
        *count = client.words.get();
        let info = client.info.get();
        let words = &info[..*count as usize];
        // SAFETY: The renderer reserves six words and the prefix fits.
        unsafe { output.copy_from_nonoverlapping(words.as_ptr(), words.len()) };
        return 0;
    }
    assert_eq!((selector, *count), (10, 3));
    // SAFETY: The GPU address query reserves exactly three output words.
    unsafe { output.cast::<[u64; 3]>().write(client.gpu.get()) };
    client.gpu_status.get()
}

/// # Safety
/// Supply separate writable Mach address and size outputs. A published
/// address is valid only for the life of the simulated client.
// SAFETY: The adapter declares this substitute with IOConnectMapMemory64's type.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_display_acquire(
    port: u32,
    kind: u32,
    _: u32,
    address: &mut u64,
    size: &mut u64,
    _: u32,
) -> i32 {
    // SAFETY: The renderer borrows the client only during this call.
    let client = unsafe { client() };
    assert_eq!((port, kind / 2), (72, PRIMARY / 2 + client.expected.get()));
    client.calls.set(client.calls.get() + 1);
    if client.map_status.get() != 0 {
        return client.map_status.get();
    }
    let buffer = client.current.get()[(kind % 2) as usize];
    let mut mapped = client.mapped.get();
    mapped[buffer] = true;
    client.mapped.set(mapped);
    *address = client.buffers[buffer] as u64;
    *size = client.length.get();
    0
}

/// # Safety
/// Use only while the runner's simulated display client is active.
// SAFETY: The native adapter declares IOConnectUnmapMemory64's SDK signature.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_display_release(_: u32, kind: u32, _: u32, _: u64) -> i32 {
    // SAFETY: A mapping belongs to the current memory type, even when a
    // second request returned the same address to another display owner.
    let client = unsafe { client() };
    let mut mapped = client.mapped.get();
    mapped[client.current.get()[(kind % 2) as usize]] = false;
    client.mapped.set(mapped);
    0
}

pub(super) fn run() {
    let mut buffers = [[0u8; 4096]; 4];
    let client = Client {
        info: Cell::new([0, 100, 8, 448, 3584, 0]),
        gpu: Cell::new([42, 0x10000, 4096]),
        words: Cell::new(6),
        length: Cell::new(4096),
        buffers: buffers.each_mut().map(|bytes| bytes.as_mut_ptr()),
        current: Cell::new([FRONT, BACK]),
        ..Client::default()
    };
    CLIENT.store(core::ptr::from_ref(&client).cast_mut(), Relaxed);
    let mut screen = Screen::default();
    client.check_geometry(&mut screen);
    client.race(&mut screen);
    for (pair, changes) in [
        ([FRONT, BACK], 4),
        ([OTHER_FRONT, BACK], 3),
        ([OTHER_FRONT, OTHER_BACK], 3),
        ([FRONT, BACK], 3),
    ] {
        client.current.set(pair);
        for _ in 0..changes {
            client.change_mode(&mut screen);
        }
    }
    let mut second = Screen {
        index: 1,
        ..Screen::default()
    };
    client.expected.set(1);
    client.current.set([OTHER_FRONT, OTHER_BACK]);
    for _ in 0..3 {
        client.change_mode(&mut second);
    }
    assert_eq!(screen.cpu, [client.buffers[FRONT], client.buffers[BACK]]);
    client.check_mapped(&screen);
    CLIENT.store(null_mut(), Relaxed);
    report(c"PASS display geometry, mode changes, partial mappings and mappings that stay in use");
}
