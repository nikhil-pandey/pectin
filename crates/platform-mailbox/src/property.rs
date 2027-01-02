// SPDX-License-Identifier: MIT
//! Board and display queries through the shared VideoCore property channel.
use pectin_platform_mailbox_channel::Sender;
pub(crate) use pectin_platform_mailbox_channel::property::{frame, query, single};

const RESPONSE: u32 = 0x8000_0000;

// The caller reports the tag status even when transport fails. An answered
// all-zero address is copied to the caller before it is rejected.
pub(crate) fn board_mac(sender: &Sender<'_>) -> (u32, Option<[u8; 6]>) {
    let mut words = [0; 8];
    let success = single(&mut words, 0x10003, 0, false, |w| sender.send(w));
    let status = words[4];
    if !success || status & RESPONSE == 0 {
        return (status, None);
    }
    let [a, b, c, d] = words[5].to_le_bytes();
    let [e, f, ..] = words[6].to_le_bytes();
    (status, Some([a, b, c, d, e, f]))
}

pub(crate) fn board_serial(sender: &Sender<'_>) -> u64 {
    let mut words = [0; 8];
    if !single(&mut words, 0x10004, 0, false, |w| sender.send(w))
        || words[4] & RESPONSE == 0
        || words[4] & !RESPONSE < 8
    {
        return 0;
    }
    u64::from(words[5]) | (u64::from(words[6]) << 32)
}

// Native board and display callers issue only these fixed-size properties.
// Count and ID need a complete, answered tag. The ordinary setters and reads
// use the transport status alone, as in vc_mailbox.cpp at 7c4949aa.
pub(crate) fn request(
    tag: u32,
    x: u32,
    y: u32,
    send: impl FnMut(&mut [u32]) -> bool,
) -> Option<[u32; 2]> {
    let (request_bytes, checked) = match tag {
        0x10002 => (0, false),                     // board revision
        0x40013 => (0, true),                      // display count
        0x40016 => (4, true),                      // indexed display ID
        0x4800e | 0x40002 | 0x48013 => (4, false), // vsync, blank, select
        0x40003 | 0x48009 => {
            let mut words = [0, 0, 0, 0, 0, x, y, 0];
            let read = tag == 0x40003;
            if !single(&mut words, tag, if read { 0 } else { 8 }, false, send)
                || (read && (words[5] == 0 || words[6] == 0))
            {
                return None;
            }
            return Some([words[5], words[6]]);
        }
        _ => return None,
    };
    let mut words = [0, 0, 0, 0, 0, x, 0];
    single(&mut words, tag, request_bytes, checked, send).then_some([words[5], 0])
}
