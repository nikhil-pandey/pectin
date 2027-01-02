//! Inbound window traces from tests/drivers/platform_host_test.cpp at 3eb82d8a.
use super::{Registers, inbound};
use core::cell::RefCell;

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
