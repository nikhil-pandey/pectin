//! Inbound window traces from tests/drivers/platform_host_test.cpp at 3eb82d8a
//! and DMA, link and arithmetic cases from b1e39a75.
use super::{Registers, dma, inbound, link_speed};
use core::cell::RefCell;

#[test]
fn dma_addresses_and_link_speed() {
    assert_eq!(dma(0), 1 << 36);
    assert_eq!(dma(0x0f_ffff_ffff), 0x1f_ffff_ffff);

    // max-link-speed is one big-endian cell. Unsupported values keep Gen 2.
    assert_eq!(link_speed(Some(&[0, 0, 0, 1])), 1);
    assert_eq!(link_speed(Some(&[0, 0, 0, 0])), 2);
    assert_eq!(link_speed(Some(&[0, 0, 0, 4])), 2);
    assert_eq!(link_speed(Some(&[1, 0, 0, 3])), 2);
    // The native fixture passed Gen 3 with lengths 4 and 8, then a missing cell.
    let gen3 = [0, 0, 0, 3, 0, 0, 0, 0];
    assert_eq!(link_speed(Some(&gen3[..4])), 3);
    assert_eq!(link_speed(Some(&gen3)), 2);
    assert_eq!(link_speed(None), 2);
}

#[test]
fn checked_arithmetic() {
    // The original helpers left the caller's previous value intact on overflow.
    fn store(out: &mut u64, value: Option<u64>) -> bool {
        let Some(value) = value else { return false };
        *out = value;
        true
    }

    let mut n = 7;
    assert!(!store(&mut n, u64::MAX.checked_add(1)) && n == 7);
    assert!(!store(&mut n, u64::MAX.checked_mul(2)) && n == 7);
    assert!(store(&mut n, u64::MAX.checked_mul(0)) && n == 0);
    assert!(store(&mut n, (u64::MAX - 1).checked_add(1)) && n == u64::MAX);
}

struct Controller {
    command: u32,
    control: u32,
    writes: RefCell<[(u32, u32); 18]>,
    used: core::cell::Cell<usize>,
}

impl Registers for Controller {
    fn read(&self, offset: u32) -> u32 {
        match offset {
            4 => self.command,
            0x4008 => self.control,
            _ => panic!("unexpected read at {offset:#x}"),
        }
    }

    fn write(&self, offset: u32, value: u32) {
        let next = self.used.get();
        self.writes.borrow_mut()[next] = (offset, value);
        self.used.set(next + 1);
    }
}

#[test]
fn inbound_windows_preserve_the_firmware_aperture() {
    // Captured sequence for BAR2 and the three extended windows.
    let windows = [
        (0x4034, 16),
        (0x4038, 0),
        (0x40b4, 1),
        (0x40d4, 21),
        (0x40d8, 16),
        (0x4110, 0),
        (0x410c, 1),
        (0x40dc, 17),
        (0x40e0, 1),
        (0x4118, 1),
        (0x4114, 1),
        (0x40e4, 0xc000_000f),
        (0x40e8, 0),
        (0x4120, 0),
        (0x411c, 0xc000_0001),
    ];
    for command in 0..8 {
        for aperture in 0..32 {
            let io = Controller {
                command: command | 0x400,
                control: (aperture << 27) | 0xa051,
                writes: RefCell::new([(0, 0); 18]),
                used: core::cell::Cell::new(0),
            };
            inbound(&io);
            let writes = io.writes.borrow();
            let mut trace = writes[..io.used.get()].iter().copied();
            if command & 6 != 6 {
                assert_eq!(trace.next(), Some((4, io.command | 6)));
            }
            let size = aperture.max(19);
            assert_eq!(trace.next(), Some((0x4008, (size << 27) | 0xb051)));
            assert!(trace.eq(windows));
        }
    }
}
