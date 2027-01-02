//! SDPCM firmware handoff and mailbox polling from cyw43455_link.cpp at 88951d6f.
#![forbid(unsafe_code)]

pub(crate) trait Port {
    fn read(&mut self, address: u32) -> Option<u32>;
    fn write(&mut self, address: u32, value: u32) -> Option<()>;
    fn now_us(&self) -> u64;
    fn sleep_ms(&mut self, ms: u32);
    fn halted(&self, mailbox: u32);
    fn ready(&self, mailbox: u32, version: u32);
}

#[repr(C)]
pub(crate) struct Mailbox {
    pub core: u32,
    pub global_flow: bool,
    pub drain: bool,
    pub halted: bool,
}

impl Mailbox {
    pub fn poll(&mut self, bus: &mut impl Port) -> Option<(u32, u32)> {
        // The firmware announces a halt once. Any command can observe it,
        // but only the station service loop ends the link.
        if self.halted {
            return None;
        }
        let status = self.core.wrapping_add(0x20);
        let signals = bus.read(status)?;
        let ack = signals & (0xe0 | (1 << 29)); // Flow-control state is read-only.
        if ack != 0 {
            bus.write(status, ack)?;
        }
        self.global_flow = signals & (1 << 4) != 0;
        self.drain |= signals & (1 << 6) != 0;
        let mut mailbox = 0;
        if signals & (1 << 7) != 0 {
            mailbox = bus.read(self.core.wrapping_add(0x4c))?;
            bus.write(self.core.wrapping_add(0x40), 2)?;
        }
        if mailbox & 0x10 != 0 {
            self.halted = true;
            bus.halted(mailbox);
            return None;
        }
        Some((signals, mailbox))
    }

    pub fn handshake(&mut self, bus: &mut impl Port) -> bool {
        let start = bus.now_us();
        loop {
            let Some((_, mailbox)) = self.poll(bus) else {
                return false;
            };
            if mailbox & 0x0a != 0 {
                let version = (mailbox >> 16) & 0xff;
                bus.ready(mailbox, version);
                return version == 4;
            }
            bus.sleep_ms(1);
            if bus.now_us().wrapping_sub(start) >= 1_000_000 {
                return false;
            }
        }
    }
}
