//! UART0 at 115200 baud, 8N1, with optional 512-byte loopback.

use std::io::{Read, Write};

pub(super) fn serial_test(loopback: bool) {
    let mut uart = native::open();
    native::configure(&uart);
    if loopback {
        let tx: [u8; 512] = std::array::from_fn(|j| (j * 31 + 7) as u8);
        let mut rx = [0u8; 512];
        check!(uart.write(&tx).ok() == Some(tx.len()));
        check!(native::drain(&uart));
        let mut used = 0;
        while used < rx.len() {
            if !native::readable(&uart) {
                eprintln!("UART timeout after {used} bytes");
                std::process::exit(1);
            }
            let count = uart.read(&mut rx[used..]).unwrap_or(0);
            check!(count > 0);
            for i in used..used + count {
                if tx[i] != rx[i] {
                    eprintln!("byte {i} expected {:02x} received {:02x}", tx[i], rx[i]);
                    std::process::exit(1);
                }
            }
            used += count;
        }
        check!(tx == rx);
        println!("UART0 512-byte loopback matched");
    }
    check!(native::close(uart));
    println!("UART0 open, 115200 baud 8N1 and close passed");
}

mod native {
    #![allow(
        unsafe_code,
        reason = "Darwin termios, poll and checked descriptor closure"
    )]

    use std::ffi::c_char;
    use std::fs::{File, OpenOptions};
    use std::mem::offset_of;
    use std::os::fd::{AsRawFd, IntoRawFd};
    use std::os::unix::fs::OpenOptionsExt;

    // Darwin sys/fcntl.h, sys/termios.h and sys/poll.h.
    const O_NOCTTY: i32 = 0x20000;
    const O_NONBLOCK: i32 = 4;
    const CS8: u64 = 0x300;
    const CLOCAL: u64 = 0x8000;
    const CREAD: u64 = 0x800;
    const B115200: u64 = 115_200;
    const TCSANOW: i32 = 0;
    const POLLIN: i16 = 1;

    #[repr(C)]
    #[derive(Default)]
    struct Termios {
        input: u64,
        output: u64,
        control: u64,
        local: u64,
        chars: [u8; 20],
        input_speed: u64,
        output_speed: u64,
    }

    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        returned: i16,
    }

    const _: () = {
        assert!(size_of::<Termios>() == 72);
        assert!(offset_of!(Termios, control) == 16 && offset_of!(Termios, input_speed) == 56);
        assert!(size_of::<PollFd>() == 8 && offset_of!(PollFd, events) == 4);
    };

    // SAFETY: Darwin uses unsigned long for speed_t and tcflag_t and unsigned
    // int for nfds_t. These calls borrow a single termios or pollfd record.
    unsafe extern "C" {
        fn perror(label: *const c_char);
        fn tcgetattr(fd: i32, attributes: &mut Termios) -> i32;
        fn cfmakeraw(attributes: &mut Termios);
        fn cfsetspeed(attributes: &mut Termios, speed: u64) -> i32;
        fn tcsetattr(fd: i32, action: i32, attributes: &Termios) -> i32;
        fn cfgetospeed(attributes: &Termios) -> u64;
        fn tcdrain(fd: i32) -> i32;
        fn poll(item: &mut PollFd, count: u32, timeout_ms: i32) -> i32;
        #[link_name = "close"]
        fn close_fd(fd: i32) -> i32;
    }

    pub(super) fn open() -> File {
        let uart = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(O_NONBLOCK | O_NOCTTY)
            .open("/dev/cu.uart0");
        if uart.is_err() {
            // SAFETY: The label is a static C string.
            unsafe { perror(c"open uart0".as_ptr()) };
        }
        check!(uart.is_ok());
        uart.unwrap()
    }

    pub(super) fn configure(uart: &File) {
        let fd = uart.as_raw_fd();
        let mut settings = Termios::default();
        // SAFETY: The descriptor stays owned by uart. The settings record
        // matches Darwin termios and no operation retains its address.
        unsafe {
            check!(tcgetattr(fd, &mut settings) == 0);
            cfmakeraw(&mut settings);
            settings.control = CS8 | CLOCAL | CREAD;
            check!(
                cfsetspeed(&mut settings, B115200) == 0 && tcsetattr(fd, TCSANOW, &settings) == 0
            );
            check!(tcgetattr(fd, &mut settings) == 0 && cfgetospeed(&settings) == B115200);
        }
    }

    pub(super) fn drain(uart: &File) -> bool {
        // SAFETY: tcdrain borrows a live UART descriptor.
        unsafe { tcdrain(uart.as_raw_fd()) == 0 }
    }

    pub(super) fn readable(uart: &File) -> bool {
        let mut item = PollFd {
            fd: uart.as_raw_fd(),
            events: POLLIN,
            returned: 0,
        };
        // SAFETY: Exactly one initialized record for the borrowed descriptor.
        unsafe { poll(&mut item, 1, 1000) == 1 }
    }

    pub(super) fn close(uart: File) -> bool {
        // SAFETY: into_raw_fd transfers sole ownership to this one close call.
        unsafe { close_fd(uart.into_raw_fd()) == 0 }
    }
}
