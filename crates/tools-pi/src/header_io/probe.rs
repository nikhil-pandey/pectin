use crate::native::{self, Controller};
use crate::uart;
use std::mem::offset_of;

// drivers/gpio/RP1IO.h. Each call sends the whole request and receives one reply.
const VERSION: u32 = 1;
const INVENTORY: u32 = 0;
const CLAIM: u32 = 1;
const READ: u32 = 2;
const WRITE: u32 = 3;
const RELEASE: u32 = 4;
const EDGES: u32 = 5;
const I2C_TRANSFER: u32 = 6;
const SPI_TRANSFER: u32 = 7;
const WATCH: u32 = 8;
const PULL_UP: u32 = 1;
const PULL_DOWN: u32 = 2;
const OUTPUT: u32 = 1;

// IOKit/IOReturn.h
const NO_DEVICE: u32 = 0xe000_02c0;
const NOT_PRIVILEGED: u32 = 0xe000_02c1;
const BAD_ARGUMENT: u32 = 0xe000_02c2;
const EXCLUSIVE_ACCESS: u32 = 0xe000_02c5;
const UNSUPPORTED: u32 = 0xe000_02c7;

#[derive(Clone, Copy)]
#[repr(C)]
pub(super) struct Request {
    version: u32,
    target: u32,
    direction: u32,
    bias: u32,
    level: u32,
    mode: u32,
    hz: u32,
    write_count: u32,
    read_count: u32,
    timeout_ms: u32,
    bytes: [u8; 256],
}

const EMPTY: Request = Request {
    version: VERSION,
    target: 0,
    direction: 0,
    bias: 0,
    level: 0,
    mode: 0,
    hz: 0,
    write_count: 0,
    read_count: 0,
    timeout_ms: 0,
    bytes: [0; 256],
};
const PIN: Request = Request {
    target: 17,
    ..EMPTY
};

#[repr(C)]
pub(super) struct Reply {
    version: u32,
    reserved: u32,
    claimed: u32,
    i2c_hz: u32,
    spi_mask: u32,
    level: u32,
    edges: u32,
    hz: u32,
    count: u32,
    interrupts: u32,
    rising: u32,
    falling: u32,
    bytes: [u8; 256],
}

impl Reply {
    pub(super) const EMPTY: Self = Self {
        version: 0,
        reserved: 0,
        claimed: 0,
        i2c_hz: 0,
        spi_mask: 0,
        level: 0,
        edges: 0,
        hz: 0,
        count: 0,
        interrupts: 0,
        rising: 0,
        falling: 0,
        bytes: [0; 256],
    };
}

const _: () = {
    assert!(size_of::<Request>() == 296 && align_of::<Request>() == 4);
    assert!(offset_of!(Request, hz) == 24 && offset_of!(Request, bytes) == 40);
    assert!(size_of::<Reply>() == 304 && align_of::<Reply>() == 4);
    assert!(offset_of!(Reply, interrupts) == 36 && offset_of!(Reply, bytes) == 48);
};

impl Controller {
    fn call(&self, op: u32, request: Request, expected: u32) -> Reply {
        let (status, reply, bytes) = self.method(op, &request);
        if status != expected {
            eprintln!(
                "method {op} target {} got {status:x} expected {expected:x}",
                request.target
            );
        }
        check!(status == expected);
        if status == 0 {
            check!(bytes == size_of::<Reply>() && reply.version == VERSION);
        }
        reply
    }
}

fn active(gpio: &Controller, i2c: &Controller, spi: &Controller) {
    for target in 0..28 {
        if (0xcf8f >> target) & 1 != 0 {
            gpio.call(CLAIM, Request { target, ..EMPTY }, EXCLUSIVE_ACCESS);
        }
    }
    gpio.call(
        CLAIM,
        Request {
            bias: PULL_UP,
            ..PIN
        },
        0,
    );
    native::settle();
    check!(gpio.call(READ, PIN, 0).level == 1);
    let high = Request { level: 1, ..PIN };
    gpio.call(WATCH, high, 0);
    check!(
        gpio.call(
            EDGES,
            Request {
                timeout_ms: 10,
                ..PIN
            },
            0
        )
        .edges
            == 0
    );
    gpio.call(WRITE, PIN, BAD_ARGUMENT);
    gpio.call(RELEASE, PIN, 0);
    gpio.call(
        CLAIM,
        Request {
            bias: PULL_DOWN,
            ..PIN
        },
        0,
    );
    native::settle();
    check!(gpio.call(READ, PIN, 0).level == 0);
    gpio.call(RELEASE, PIN, 0);

    let other = Controller::open(c"PectinRP1GPIO");
    other.call(
        CLAIM,
        Request {
            direction: OUTPUT,
            ..PIN
        },
        0,
    );
    gpio.call(CLAIM, PIN, EXCLUSIVE_ACCESS);
    other.call(WRITE, high, 0);
    check!(other.call(READ, PIN, 0).level != 0);
    other.call(WRITE, PIN, 0);
    check!(other.call(READ, PIN, 0).level == 0);
    check!(other.close());
    gpio.call(CLAIM, PIN, 0);
    gpio.call(RELEASE, PIN, 0);
    println!("GPIO17 input pulls, watch, output, exclusivity and automatic release passed");

    i2c.call(
        I2C_TRANSFER,
        Request {
            target: 0x44,
            read_count: 1,
            ..EMPTY
        },
        NO_DEVICE,
    );
    println!("I2C1 empty bus reported an address NACK as expected");
    let mut transfer = Request {
        hz: 1_000_000,
        write_count: 4,
        read_count: 4,
        ..EMPTY
    };
    transfer.bytes[..4].copy_from_slice(&[0xa5, 0x5a, 0xff, 0]);
    let result = spi.call(SPI_TRANSFER, transfer, 0);
    check!(result.hz == transfer.hz && result.count == 4);
    println!(
        "SPI0 CE0 completed {} bytes at {} Hz",
        result.count, result.hz
    );
    check!(gpio.call(INVENTORY, EMPTY, 0).claimed & (1 << 17) == 0);
}

pub(super) fn run() {
    native::start_alarm();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let empty = args == ["--empty-header"];
    let denied = args == ["--logged-out"];
    let loopback = args == ["--loopback"];
    check!(args.is_empty() || empty || denied || loopback);
    let gpio = Controller::open(c"PectinRP1GPIO");
    let i2c = Controller::open(c"PectinRP1I2C");
    let spi = Controller::open(c"PectinRP1SPI");

    let pins = gpio.call(INVENTORY, EMPTY, 0);
    let wire = i2c.call(INVENTORY, EMPTY, 0);
    let ssi = spi.call(INVENTORY, EMPTY, 0);
    println!(
        "reserved={:x} claimed={:x} GPIO IRQ={:x} I2C={} SPI={:x}",
        pins.reserved, pins.claimed, pins.interrupts, wire.i2c_hz, ssi.spi_mask
    );
    check!(
        pins.reserved == 0xcf8f && pins.interrupts == 1 && pins.i2c_hz == 0 && pins.spi_mask == 0
    );
    check!(wire.i2c_hz == 100_000 && wire.reserved == 0 && wire.spi_mask == 0);
    check!(ssi.spi_mask == 3 && ssi.reserved == 0 && ssi.i2c_hz == 0);
    gpio.call(I2C_TRANSFER, EMPTY, UNSUPPORTED);
    i2c.call(SPI_TRANSFER, EMPTY, UNSUPPORTED);
    spi.call(READ, PIN, UNSUPPORTED);
    println!("RP1 parent and controller isolation passed");
    if empty {
        active(&gpio, &i2c, &spi);
    } else if denied {
        check!(native::user_id() != 0);
        gpio.call(CLAIM, PIN, NOT_PRIVILEGED);
        println!("A user who is not logged in cannot use the pins");
    } else {
        uart::serial_test(loopback);
    }
    check!(spi.close());
    check!(i2c.close());
    check!(gpio.close());
}
