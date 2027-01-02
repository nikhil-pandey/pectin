// SPDX-License-Identifier: MIT
//! Board and display queries through the shared VideoCore property channel.
use pectin_platform_mailbox_channel::Sender;
pub(crate) use pectin_platform_mailbox_channel::property::{query, request, single};

const RESPONSE: u32 = 0x8000_0000;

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
