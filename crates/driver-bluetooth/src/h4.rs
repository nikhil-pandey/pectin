//! H4 wire state from drivers/bluetooth/h4.hpp at 0f46335.
//! BlueTool probes and report publication from bluetooth_cyw43455.cpp at fa7c578.
//! Synchronous firmware commands from bluetooth_cyw43455.cpp at fb64a6e.
#![forbid(unsafe_code)]

use core::slice;

pub const RESET: u16 = 0x0c03;
pub const READ_CHIP_VERSION: u16 = 0xfc79;
pub const READ_LOCAL_VERSION: u16 = 0x1001;
const LE_CREATE_CONNECTION_CANCEL: u16 = 0x200e;
const COMMAND_COMPLETE: u8 = 0x0e;
const LE_META_EVENT: u8 = 0x3e;

// Complete H4 events, including the command credit, opcode and status.
const RESET_REPLY: &[u8; 7] = &[4, 0x0e, 4, 1, 3, 0x0c, 0];
const CHIP_REPLY: &[u8; 13] = &[4, 0x0e, 10, 1, 0x79, 0xfc, 0, 0x5c, 0, 0, 0, 0, 0];
const LOCAL_VERSION_REPLY: &[u8; 15] = &[4, 0x0e, 12, 1, 1, 0x10, 0, 8, 0, 0, 8, 0x0f, 0, 0x86, 0];

#[derive(PartialEq, Eq)]
pub enum CommandReply {
    Ignore,
    Success,
    Failure,
}

/// A failed Command Complete still ends the exchange and supplies a response.
pub fn command_reply(opcode: u16, event: u8, parameters: &[u8]) -> CommandReply {
    let [_, low, high, status, ..] = parameters else {
        return CommandReply::Ignore;
    };
    if event != COMMAND_COMPLETE || u16::from_le_bytes([*low, *high]) != opcode {
        CommandReply::Ignore
    } else if *status == 0 {
        CommandReply::Success
    } else {
        CommandReply::Failure
    }
}

pub fn baud_payload(baud: u32) -> [u8; 6] {
    let [a, b, c, d] = baud.to_le_bytes();
    [0, 0, a, b, c, d]
}

pub fn is_bluetool(process: &[u8; 32]) -> bool {
    process.starts_with(b"BlueTool\0")
}

pub enum BlueToolCommand<'a> {
    Pending,
    Forward(&'a [u8]),
    Answer(u16, &'static [u8]),
}

/// The serial port clears used on discard. At entry the buffer holds at most
/// one incomplete command. Consuming a byte completes at most one packet, so
/// no following bytes need to be moved when resynchronizing or forwarding.
pub fn bluetool_command<'a>(
    packet: &'a mut [u8; 264],
    used: &mut u32,
    byte: u8,
) -> BlueToolCommand<'a> {
    let Some(slot) = packet.get_mut(*used as usize) else {
        *used = 0;
        return BlueToolCommand::Pending;
    };
    *slot = byte;
    if packet[0] != 1 {
        *used = 0;
        return BlueToolCommand::Pending;
    }
    *used += 1;
    if *used < 4 || *used < 4 + u32::from(packet[3]) {
        return BlueToolCommand::Pending;
    }
    let count = *used as usize;
    *used = 0;
    // BlueTool on 26B131 recognizes chip 0x5c and LMP subversion 0x0086.
    // Firmware is already loaded. Only these three probes receive local replies.
    let opcode = u16::from_le_bytes([packet[1], packet[2]]);
    let reply: &'static [u8] = match opcode {
        RESET => RESET_REPLY,
        READ_CHIP_VERSION => CHIP_REPLY,
        READ_LOCAL_VERSION => LOCAL_VERSION_REPLY,
        _ => return BlueToolCommand::Forward(&packet[..count]),
    };
    BlueToolCommand::Answer(opcode, reply)
}

// Bluetooth Core, Vol 4, Parts A and E §5.4. ACL, synchronous and ISO
// payloads are opaque, even if they look like commands or completions.
#[repr(C)]
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Default))]
pub struct H4Data {
    pub remaining: u16,
    pub header: u8,
    pub low: u8,
    pub kind: u8,
}

impl H4Data {
    fn idle(&self) -> bool {
        self.remaining == 0 && self.header == 0
    }

    fn consume(&mut self, byte: u8) -> bool {
        if self.remaining != 0 {
            self.remaining -= 1;
        } else if self.header != 0 {
            self.header -= 1;
            if self.header == 0 {
                self.remaining = match self.kind {
                    3 => u16::from(byte),
                    5 => u16::from_le_bytes([self.low, byte & 0x3f]),
                    _ => u16::from_le_bytes([self.low, byte]),
                };
            } else if self.header == 1 {
                self.low = byte;
            }
        } else {
            self.header = match byte {
                2 | 5 => 4,
                3 => 3,
                _ => return false,
            };
            self.kind = byte;
        }
        true
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Default))]
pub struct H4Commands {
    pub data: H4Data,
    pub header: u8,
    pub remaining: u8,
    pub opcode: u16,
}

impl H4Commands {
    pub fn idle(&self) -> bool {
        self.remaining == 0 && self.header == 0 && self.data.idle()
    }

    /// Return the opcode only on the last byte. The driver can also advance
    /// a copy to find a discard boundary without counting unsent commands.
    pub fn command(&mut self, byte: u8) -> u16 {
        if self.remaining != 0 {
            self.remaining -= 1;
        } else if self.header == 0 {
            if !self.data.consume(byte) && byte == 1 {
                self.header = 3;
            }
            return 0;
        } else {
            self.header -= 1;
            match self.header {
                2 => self.opcode = u16::from(byte),
                1 => self.opcode |= u16::from(byte) << 8,
                _ => self.remaining = byte,
            }
        }
        if self.header == 0 && self.remaining == 0 {
            self.opcode
        } else {
            0
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct ChipReports {
    pub queries: u32,
    pub replies: u32,
    pub substituted: u32,
    pub cancels: u32,
    pub cancel_replies: u32,
    pub withheld: u32,
    pub completions_withheld: u32,
    pub open_cancels: u32,
    pub completion_due: bool,
    pub status: u8,
    pub chip: u8,
    pub length: u8,
}

#[repr(u8)]
pub enum Publication {
    Unchanged,
    Counters,
    WithChip,
}

impl ChipReports {
    // Copy just the fields published in IORegistry. A wholesale copy
    // includes the wire parser state and pulls in memcpy using XNU's x18.
    #[inline(never)]
    pub fn snapshot(&self, to: &mut Self) {
        to.queries = self.queries;
        to.replies = self.replies;
        to.substituted = self.substituted;
        to.cancels = self.cancels;
        to.cancel_replies = self.cancel_replies;
        to.withheld = self.withheld;
        to.completions_withheld = self.completions_withheld;
        to.status = self.status;
        to.chip = self.chip;
        to.length = self.length;
    }

    /// Compare the two worker snapshots. Until the first chip reply, only
    /// the counters have values to publish in the registry.
    pub fn publication(&self, before: &Self) -> Publication {
        if self.queries == before.queries
            && self.replies == before.replies
            && self.cancels == before.cancels
            && self.cancel_replies == before.cancel_replies
            && self.completions_withheld == before.completions_withheld
        {
            Publication::Unchanged
        } else if self.replies == 0 {
            Publication::Counters
        } else {
            Publication::WithChip
        }
    }

    /// Only account for bytes sent over UART. BlueTool probes are handled locally.
    pub fn sent(&mut self, opcode: u16) {
        match opcode {
            READ_CHIP_VERSION => self.queries = self.queries.wrapping_add(1),
            LE_CREATE_CONNECTION_CANCEL => {
                self.cancels = self.cancels.wrapping_add(1);
                self.open_cancels = self.open_cancels.wrapping_add(1);
            }
            RESET => {
                self.open_cancels = 0;
                self.completion_due = false;
            }
            _ => {}
        }
    }
}

#[repr(C)]
pub struct H4Receive {
    pub data: H4Data,
    pub packet: [u8; 3 + 255],
    pub used: u16,
    pub passthrough: u8,
}

impl H4Receive {
    pub fn clear(&mut self) {
        self.data = H4Data {
            remaining: 0,
            header: 0,
            low: 0,
            kind: 0,
        };
        self.packet.fill(0);
        self.used = 0;
        self.passthrough = 0;
    }

    pub fn idle(&self) -> bool {
        self.used == 0 && self.passthrough == 0 && self.data.idle()
    }

    /// Return a single byte, an event (or its header), or nothing. The ring
    /// writer clears used after consuming the event, including a substitution.
    pub fn receive<'a>(&'a mut self, byte: &'a u8, report: &mut ChipReports) -> &'a [u8] {
        if self.passthrough != 0 {
            self.passthrough -= 1;
            return slice::from_ref(byte);
        }
        if self.used == 0 && (self.data.consume(*byte) || *byte != 4) {
            return slice::from_ref(byte);
        }

        // The one-byte event length bounds every complete packet at 258 bytes.
        let index = usize::from(self.used);
        if index >= self.packet.len() {
            return &[];
        }
        self.packet[index] = *byte;
        self.used += 1;
        if self.used < 3 {
            return &[];
        }
        let event = self.packet[1];
        let length = self.packet[2];
        if self.used == 3
            && event != COMMAND_COMPLETE
            && !(event == LE_META_EVENT && report.completion_due)
        {
            self.passthrough = length;
        } else if self.used < 3 + u16::from(length) {
            return &[];
        } else if event == COMMAND_COMPLETE && length >= 4 {
            match u16::from_le_bytes([self.packet[4], self.packet[5]]) {
                LE_CREATE_CONNECTION_CANCEL => {
                    report.cancel_replies = report.cancel_replies.wrapping_add(1);
                    // After a scan the chip can send a spurious cancel reply
                    // and a cancelled connection. Either can restart bluetoothd.
                    if report.open_cancels == 0 {
                        report.withheld = report.withheld.wrapping_add(1);
                        report.completion_due = true;
                        self.used = 0;
                        return &[];
                    }
                    report.open_cancels -= 1;
                    report.completion_due = false;
                }
                READ_CHIP_VERSION => {
                    report.replies = report.replies.wrapping_add(1);
                    report.status = self.packet[6];
                    report.length = length;
                    report.chip = if length >= 5 { self.packet[7] } else { 0 };
                    // Record the chip's answer before applying the existing
                    // macOS mapping or replacing a failed or incomplete answer.
                    if report.status != 0 || length < 5 {
                        report.substituted = report.substituted.wrapping_add(1);
                        return CHIP_REPLY;
                    }
                    self.packet[7] = 0x5c;
                }
                _ => {}
            }
        } else if event == LE_META_EVENT && length >= 2 && matches!(self.packet[3], 1 | 0x0a) {
            // A cancel sent while this event was buffered may own the completion.
            let unasked = report.completion_due && report.open_cancels == 0 && self.packet[4] == 2;
            report.completion_due = false;
            if unasked {
                report.completions_withheld = report.completions_withheld.wrapping_add(1);
                self.used = 0;
                return &[];
            }
        }
        &self.packet[..=index]
    }
}
