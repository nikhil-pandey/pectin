// SPDX-License-Identifier: MIT
//! Shared clock reservation and exact writes from drivers/display/{display_session,
//! checked_clocks}.hpp at 7b7c7614. The caller holds the HDMI lock throughout.
#![forbid(unsafe_code)]

use super::{ClockStatus, Rates, clock_floor, clock_request, clock_status};
use pectin_platform_mailbox_channel::{Mailbox, RATE, Reply, clock};

const M2MC: u32 = 13;
const PIXEL_BVB: u32 = 14;
const DISP: u32 = 16;

// The native driver uses the unlocked property sender. Each operation
// independently checks readiness and acquires the shared mailbox lock.
fn exchange(mailbox: &impl Mailbox, tag: u32, id: u32, value: u32) -> Option<u32> {
    clock::request(tag, id, value, 0, |words| {
        matches!(mailbox.exchange(words), Reply::Received)
    })
}

#[repr(u8)]
#[derive(PartialEq, Eq)]
pub enum Peer {
    Untracked,
    Native,
    Firmware,
    Paired,
}

pub fn prepare(mailbox: &impl Mailbox, target: u32, peer: Peer, peer_hz: u32) -> Option<Rates> {
    let floor = match peer {
        Peer::Untracked => Rates::default(),
        // Only the live peer is binding unless taking over both outputs.
        Peer::Native | Peer::Paired => clock_floor(target, peer_hz, peer == Peer::Paired),
        Peer::Firmware => Rates {
            first: exchange(mailbox, RATE, M2MC, 0)?,
            second: exchange(mailbox, RATE, PIXEL_BVB, 0)?,
            third: exchange(mailbox, RATE, DISP, 0)?,
        },
    };
    // Checked clock replies reject zero rates before the next query.
    let first = exchange(mailbox, clock::MAX_RATE, M2MC, 0)?;
    let third = exchange(mailbox, clock::MAX_RATE, DISP, 0)?;
    let request = clock_request(target, peer_hz, first, third, peer == Peer::Firmware, floor);
    for (index, hz, minimum) in [
        (0, request.first, floor.first),
        (1, request.second, floor.second),
        (2, request.third, floor.third),
    ] {
        if !matches!(
            clock_status(index, hz, minimum, first, third),
            ClockStatus::Ready
        ) {
            return None;
        }
    }
    Some(request)
}

// Apply only after all affected outputs have stopped. An adjusted rate,
// failed write or rejected enable stops the sequence without rollback.
pub fn apply(mailbox: &impl Mailbox, plan: Rates) -> bool {
    if plan.first == 0 || plan.second == 0 {
        return false;
    }
    for (id, hz) in [
        (M2MC, plan.first),
        (PIXEL_BVB, plan.second),
        (DISP, plan.third),
    ] {
        if hz != 0 && exchange(mailbox, clock::SET_RATE, id, hz) != Some(hz) {
            return false;
        }
        if exchange(mailbox, clock::SET_STATE, id, 1).is_none() {
            return false;
        }
    }
    true
}
