//! SDPCM firmware handoff and mailbox polling from cyw43455_link.cpp at 88951d6f.
#![forbid(unsafe_code)]

pub(crate) trait Port {
    fn read(&mut self, address: u32) -> Option<u32>;
    fn write(&mut self, address: u32, value: u32) -> Option<()>;
    fn read_frame(&mut self, bytes: &mut [MaybeUninit<u8>]) -> bool;
    fn write_frame(&mut self, bytes: &[u8]) -> bool;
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

// The reference profile uses its own frame and priority
// helpers. Production and the hosted Rust profile share station.rs directly.
#[cfg(native_wifi_reference)]
use crate::link_host::reference::frames as profile;
#[cfg(not(native_wifi_reference))]
use crate::station as profile;
use core::mem::MaybeUninit;

#[repr(C)]
pub(crate) struct Flow {
    pub sequence: u8,
    pub credit: u8,
    pub priority: u8,
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Tx {
    Sent,
    Blocked,
    Failed,
}

pub(crate) const MAX_FRAME: usize = 1536;

impl Flow {
    pub fn blocked(&self, global: bool, category: u8) -> bool {
        let credit = self.credit.wrapping_sub(self.sequence);
        credit == 0 || credit >= 0x80 || global || profile::flow_stopped(self.priority, category)
    }

    /// Prepare the exact padded transfer. The caller advances the sequence
    /// only after a successful FIFO write.
    pub fn packet(
        &self,
        global: bool,
        station: u8,
        packet: &[u8],
        category: u8,
        frame: &mut [MaybeUninit<u8>; MAX_FRAME],
    ) -> Result<usize, Tx> {
        let authentication = matches!(station, 1 | 2) && profile::eapol_frame(packet);
        if (station != 3 && !authentication) || !(14..=1514).contains(&packet.len()) {
            return Err(Tx::Failed);
        }
        if self.blocked(global, category) {
            return Err(Tx::Blocked);
        }
        let size = 16 + packet.len();
        let padded = if size > 512 {
            (size + 511) & !511
        } else {
            (size + 3) & !3
        };
        let mut header = [0; 16];
        profile::pack_station_data(&mut header, size as u16, self.sequence, category);
        let (head, rest) = frame.split_at_mut(16);
        crate::station::copy_field(head, &header);
        let Some((data, tail)) = rest.split_at_mut_checked(packet.len()) else {
            return Err(Tx::Failed);
        };
        crate::station::copy_field(data, packet);
        let Some(padding) = tail.get_mut(..padded - size) else {
            return Err(Tx::Failed);
        };
        crate::station::copy_field(padding, &[0; 512]);
        Ok(padded)
    }
}
