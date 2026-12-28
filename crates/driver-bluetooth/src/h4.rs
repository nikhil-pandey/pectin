//! H4 wire state from drivers/bluetooth/h4.hpp at 0f46335.
#![forbid(unsafe_code)]

use core::slice;

const RESET: u16 = 0x0c03;
const READ_CHIP_VERSION: u16 = 0xfc79;
const LE_CREATE_CONNECTION_CANCEL: u16 = 0x200e;
const COMMAND_COMPLETE: u8 = 0x0e;
const LE_META_EVENT: u8 = 0x3e;

// Bluetooth Core, Vol 4, Parts A and E §5.4. ACL, synchronous and ISO
// payloads are opaque, even if they look like commands or completions.
#[repr(C)]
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

impl ChipReports {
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
    pub fn idle(&self) -> bool {
        self.used == 0 && self.passthrough == 0 && self.data.idle()
    }

    /// Return a single byte, an event (or its header), or nothing. The native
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
                        return &[4, 0x0e, 10, 1, 0x79, 0xfc, 0, 0x5c, 0, 0, 0, 0, 0];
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
