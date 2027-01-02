//! Read-only board identity acquisition from keystore_identity.cpp and
//! the VideoCore property readers in vc_mailbox.cpp at 33de758c.
#![forbid(unsafe_code)]

use crate::erase;
use crate::identity::HardwareInputs;
use pectin_platform_mailbox_channel::{Mailbox, Reply, property};

fn serial(channel: &impl Mailbox) -> u64 {
    let mut words = [0; 8];
    let read = property::single(&mut words, 0x10004, 0, false, |w| {
        matches!(channel.exchange(w), Reply::Received)
    });
    if !read || words[4] & 0x8000_0000 == 0 || words[4] & 0x7fff_ffff < 8 {
        return 0;
    }
    u64::from(words[5]) | (u64::from(words[6]) << 32)
}

fn private_otp(channel: &impl Mailbox, key: &mut [u8; 32]) -> bool {
    let mut request = [0; 16];
    let mut present = 0;
    if channel.read_private_otp(&mut request)
        && request[4] & 0x8000_0000 != 0
        && request[4] & 0x7fff_ffff >= 40
        && request[5] == 0
        && request[6] == 8
    {
        for (slot, word) in key.as_chunks_mut::<4>().0.iter_mut().zip(&request[7..15]) {
            present |= word;
            crate::identity::copy_field(slot, &word.to_le_bytes());
        }
    }
    erase::request(&mut request);
    present != 0
}

// Only the first, serialized boot call reaches these property reads.
// Keep the board revision cached for later clock and inventory probes.
pub fn collect(
    input: &mut HardwareInputs,
    channel: &impl Mailbox,
    revision: &mut u32,
    prepare: impl FnOnce() -> bool,
    ethernet: impl FnOnce(&mut [u8; 6]) -> bool,
) {
    if prepare() {
        let send = |words: &mut [u32]| matches!(channel.exchange(words), Reply::Received);
        if let Some(address) = property::board_mac(send).1 {
            input.mac = address;
            input.has_mac = address != [0; 6];
        }
        if *revision == 0 {
            *revision = property::request(0x10002, 0, 0, send).map_or(0, |[value, _]| value);
        }
        input.board_rev = *revision;
        input.serial = serial(channel);
        input.has_serial = input.serial != 0;
        input.has_otp_key = private_otp(channel, &mut input.otp_key);
    }
    if !input.has_mac {
        input.has_mac = ethernet(&mut input.mac);
    }
}
