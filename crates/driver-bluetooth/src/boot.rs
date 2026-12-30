//! CYW43455 cold start from drivers/bluetooth/bluetooth_cyw43455.cpp at d43c94f.
//! Only the bring-up thread uses this polling transport, before IRQ publication.
#![forbid(unsafe_code)]

use crate::h4::{self, CommandReply};
use crate::hcd;
use pectin_platform_firmware::radio;

const DATA: u32 = 0;
const INTERRUPTS: u32 = 4;
const FIFO: u32 = 8;
const LINE: u32 = 0x0c;
const MODEM: u32 = 0x10;
const STATUS: u32 = 0x14;
const RX_READY: u32 = 1;
const TX_READY: u32 = 0x20;
const TX_EMPTY: u32 = 0x40;
const ROM_BAUD: u32 = 115_200;
const HIGH_BAUD: u32 = 3_000_000;
const BYTE_TIMEOUT_US: u64 = 200_000;

#[repr(u8)]
pub enum Failure {
    RomReset,
    Minidriver,
    FirmwareReset,
    OperationalBaud,
    Verification,
}

pub trait Controller {
    fn read(&self, offset: u32) -> u32;
    fn write(&self, offset: u32, value: u32);
    fn now(&self) -> u64;
    fn delay_us(&self, us: u32);
    fn sleep_ms(&self, ms: u32);
    fn failed(&self, error: Failure);
    fn ready(&self, baud: u32);
    fn truncated(&self, record: u32, offset: u32);
    fn rejected(&self, record: u32, opcode: u16, length: u8);
    fn version(&self, record_count: u32, hci: u8, revision: u16, manufacturer: u16, lmp: u16);
    fn address(&self, bytes: &[u8; 6]);
}

// UARTA has a 96 MHz clock and a 16x divider. Only the two boot rates
// are programmed, with a FIFO reset and up to 64 stale bytes drained.
fn local_baud(io: &impl Controller, baud: u32) {
    let divisor = ((96_000_000 + baud * 8) / (baud * 16)).max(1);
    let start = io.now();
    while io.read(STATUS) & TX_EMPTY == 0 {
        if io.now().wrapping_sub(start) > 50_000 {
            break;
        }
        io.delay_us(10);
    }
    io.write(INTERRUPTS, 0);
    io.write(LINE, 0x83); // 8N1 with divisor latch enabled
    io.write(DATA, divisor & 0xff);
    io.write(INTERRUPTS, (divisor >> 8) & 0xff);
    io.write(LINE, 3);
    io.write(FIFO, 7);
    io.write(MODEM, 0x22); // RTS and auto flow control
    for _ in 0..64 {
        if io.read(STATUS) & RX_READY == 0 {
            break;
        }
        io.read(DATA);
    }
}

fn transmit(io: &impl Controller, byte: u8) -> bool {
    let start = io.now();
    loop {
        if io.read(STATUS) & TX_READY != 0 {
            io.write(DATA, u32::from(byte));
            return true;
        }
        if io.now().wrapping_sub(start) >= BYTE_TIMEOUT_US {
            return false;
        }
        io.delay_us(2);
    }
}

fn receive(io: &impl Controller, timeout_us: u64) -> Option<u8> {
    let start = io.now();
    loop {
        if io.read(STATUS) & RX_READY != 0 {
            return Some(io.read(DATA) as u8);
        }
        if io.now().wrapping_sub(start) >= timeout_us {
            return None;
        }
        // Preserve the second clock sample before switching to sleep.
        if io.now().wrapping_sub(start) > 2_000 {
            io.sleep_ms(1);
        } else {
            io.delay_us(10);
        }
    }
}

fn command(
    io: &impl Controller,
    opcode: u16,
    parameters: &[u8],
    response: &mut [u8],
    timeout_ms: u32,
) -> Option<usize> {
    let [low, high] = opcode.to_le_bytes();
    let length = u8::try_from(parameters.len()).ok()?;
    for byte in [1, low, high, length]
        .into_iter()
        .chain(parameters.iter().copied())
    {
        if !transmit(io, byte) {
            return None;
        }
    }

    let deadline = io.now().wrapping_add(u64::from(timeout_ms) * 1_000);
    while io.now() < deadline {
        let remaining = deadline.wrapping_sub(io.now());
        if receive(io, remaining.min(500_000)) != Some(4) {
            continue;
        }
        let event = receive(io, BYTE_TIMEOUT_US)?;
        let count = usize::from(receive(io, BYTE_TIMEOUT_US)?);
        // Every boot caller supplies at least 16 scratch bytes. Only a
        // matching reply is consumed. Read the entire event off the wire
        // even when the caller needs just its prefix.
        for index in 0..count {
            let byte = receive(io, BYTE_TIMEOUT_US)?;
            if let Some(slot) = response.get_mut(index) {
                *slot = byte;
            }
        }
        let reply = h4::command_reply(opcode, event, &response[..response.len().min(count)]);
        if reply == CommandReply::Ignore {
            continue;
        }
        return (reply == CommandReply::Success).then_some(count);
    }
    None
}

fn reset(io: &impl Controller, attempts: u32) -> bool {
    let mut reply = [0; 16];
    for _ in 0..attempts {
        if command(io, h4::RESET, &[], &mut reply, 350).is_some() {
            return true;
        }
        io.sleep_ms(50);
    }
    false
}

fn high_baud(io: &impl Controller) -> bool {
    let mut reply = [0; 16];
    if command(io, 0xfc18, &h4::baud_payload(HIGH_BAUD), &mut reply, 500).is_none() {
        return false;
    }
    io.sleep_ms(10);
    local_baud(io, HIGH_BAUD);
    io.sleep_ms(10);
    true
}

fn read_bytes(word: &mut impl FnMut(u32) -> u32, offset: u32, dest: &mut [u8]) {
    let bytes = radio::bytes(word, offset, dest.len());
    for (out, byte) in dest.iter_mut().zip(bytes) {
        *out = byte;
    }
}

pub fn upload(io: &impl Controller, mut word: impl FnMut(u32) -> u32, size: u32) -> bool {
    local_baud(io, ROM_BAUD);
    if !reset(io, 6) {
        io.failed(Failure::RomReset);
        return false;
    }
    let fast = high_baud(io);
    io.ready(if fast { HIGH_BAUD } else { ROM_BAUD });
    let mut reply = [0; 32];
    if command(io, 0xfc2e, &[], &mut reply, 500).is_none() {
        io.failed(Failure::Minidriver);
        return false;
    }
    io.sleep_ms(50);

    let mut offset = 0;
    let mut records = 0;
    let mut payload = [0; 255];
    while offset < size {
        let remaining = size - offset;
        if remaining < 3 {
            return false;
        }
        let mut header = [0; 3];
        read_bytes(&mut word, offset, &mut header);
        let record = hcd::record(&header, remaining);
        if record.truncated {
            io.truncated(records, offset);
            return false;
        }
        let parameters = &mut payload[..usize::from(record.length)];
        read_bytes(&mut word, offset + 3, parameters);
        if command(io, record.opcode, parameters, &mut reply, 1_000).is_none() {
            io.rejected(records, record.opcode, record.length);
            return false;
        }
        offset += 3 + u32::from(record.length);
        records += 1;
    }

    local_baud(io, ROM_BAUD);
    io.sleep_ms(250);
    local_baud(io, ROM_BAUD);
    if !reset(io, 6) {
        io.failed(Failure::FirmwareReset);
        return false;
    }
    if let Some(12..) = command(io, h4::READ_LOCAL_VERSION, &[], &mut reply, 500) {
        io.version(
            records,
            reply[4],
            u16::from_le_bytes([reply[5], reply[6]]),
            u16::from_le_bytes([reply[8], reply[9]]),
            u16::from_le_bytes([reply[10], reply[11]]),
        );
    }
    true
}

pub fn finish(io: &impl Controller, mut mac: [u8; 6], found: bool) -> bool {
    if found {
        mac[5] ^= 1;
    }
    let mut address = mac;
    address.reverse();
    let mut reply = [0; 32];
    if command(io, 0xfc01, &address, &mut reply, 500).is_some() {
        io.address(&mac);
    }
    if !high_baud(io) {
        io.failed(Failure::OperationalBaud);
        return false;
    }
    if !reset(io, 4) {
        io.failed(Failure::Verification);
        return false;
    }
    true
}
