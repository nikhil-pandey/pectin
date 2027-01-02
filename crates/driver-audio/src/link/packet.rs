// SPDX-License-Identifier: MIT
//! Firmware packet ownership from drivers/audio/hdmi_audio_bcm2712.cpp
//! and drivers/display/{bounded_sample,core_positions}.hpp at 1d7f4150.
#![forbid(unsafe_code)]

use super::{Bank, Link, PACKET_CONFIG, PACKET_STATUS, Playback, Poll, Register, Registers, Wait};
pub(super) use crate::hdmi::packet::ENABLE;
use crate::hdmi::packet::{
    AUDIO_MASK as SLOT, AUDIO_OFFSET, Image as Packet, WORDS as GROUP_WORDS,
};
use crate::loan::Loan;

// A packet group includes every unused word. Confirm all nine, even for
// a shorter InfoFrame, so we never take over a replacement owner's packet.
const WORDS: [Register; GROUP_WORDS] = {
    let start = AUDIO_OFFSET;
    let mut words = [Register::new(Bank::Packet, start); GROUP_WORDS];
    let mut index = 0;
    while index < words.len() {
        words[index] = Register::new(Bank::Packet, start + 4 * index as u32);
        index += 1;
    }
    words
};

#[repr(C)]
pub struct Slot {
    pub loan: Loan<GROUP_WORDS>,
    pub quiesced: bool,
    pub enable_only: bool,
    pub armed: bool,
}

impl<R: Registers> Link<'_, R> {
    fn wait_packet(&self, enabled: bool) -> Poll {
        Wait::Packet(self.state).bits(self.io, PACKET_STATUS, SLOT, if enabled { SLOT } else { 0 })
    }

    fn slot_config(&self, enabled: bool) -> Option<u32> {
        if !self.current() {
            return None;
        }
        let config = self.io.read(PACKET_CONFIG);
        (self.current() && config & ENABLE != 0 && (config & SLOT != 0) == enabled)
            .then_some(config)
    }
}

impl<R: Registers> Playback<'_, R> {
    fn change_slot(&self, before: bool, after: bool) -> bool {
        if !self.connected() {
            return false;
        }
        let Some(config) = self.link.slot_config(before) else {
            return false;
        };
        let updated = if after { config | SLOT } else { config & !SLOT };
        self.link.io.write(PACKET_CONFIG, updated);
        self.link.slot_config(after).is_some()
    }

    fn read_packet(&self, enabled: bool, out: &mut Packet) -> bool {
        if !self.connected() || self.link.slot_config(enabled).is_none() {
            return false;
        }
        for (word, &register) in out.iter_mut().zip(&WORDS) {
            if !self.link.current() {
                return false;
            }
            *word = self.link.io.read(register);
        }
        self.link.slot_config(enabled).is_some() && self.connected()
    }

    fn expected_packet(&self, slot: &Slot, observed: &mut Packet) -> bool {
        self.read_packet(slot.armed, observed)
            && slot.loan.matches(self.link.state, observed, slot.armed)
    }

    fn set_enabled(&self, slot: &mut Slot, enabled: bool) -> bool {
        if !self.change_slot(slot.armed, enabled) {
            return false;
        }
        slot.armed = enabled;
        slot.loan.report_enabled(self.link.state, enabled)
    }

    pub fn take_slot(&self, slot: &mut Slot) -> bool {
        if !self.link.current() {
            return false;
        }
        let config = self.link.io.read(PACKET_CONFIG);
        let armed = config & SLOT != 0;
        let mut before = [0; GROUP_WORDS];
        if config & ENABLE == 0
            || !self.read_packet(armed, &mut before)
            || !self.change_slot(armed, false)
        {
            return false;
        }
        let idle = self.link.wait_packet(false);
        let mut parked = [0; GROUP_WORDS];
        let unchanged = self.read_packet(false, &mut parked) && before == parked;
        if !unchanged || !matches!(idle, Poll::Matched) {
            // Only undo a flag change when every word still matches. A retry
            // can accept an independent rearm, but must never rearm this slot.
            if armed && !(unchanged && self.change_slot(false, true)) && self.link.current() {
                slot.enable_only = slot.loan.note_missing(self.link.state);
            }
            return false;
        }
        slot.loan.capture(self.link.state, &parked, armed)
    }

    fn write_packet(&self, slot: &mut Slot, packet: &Packet) -> bool {
        let mut observed = [0; GROUP_WORDS];
        if slot.armed || !self.expected_packet(slot, &mut observed) {
            return false;
        }
        for (index, (&word, &register)) in packet.iter().zip(&WORDS).enumerate() {
            if self.link.slot_config(false).is_none() {
                return false;
            }
            self.link.io.write(register, word);
            // A retry must see the exact last confirmed image, even when a
            // write failed halfway through restoring the original packet.
            if !self.link.current()
                || self.link.io.read(register) != word
                || !self.link.current()
                || !slot.loan.report_word(self.link.state, index, word)
            {
                return false;
            }
        }
        self.expected_packet(slot, &mut observed)
    }

    pub(super) fn enable_packet(&self, slot: &mut Slot, packet: &Packet) -> bool {
        matches!(self.link.wait_packet(false), Poll::Matched)
            && self.write_packet(slot, packet)
            && self.set_enabled(slot, true)
            && matches!(self.link.wait_packet(true), Poll::Matched)
            && self.expected_packet(slot, &mut [0; GROUP_WORDS])
    }

    fn restore(&self, slot: &mut Slot, owned: bool) -> bool {
        let mut original = [0; GROUP_WORDS];
        if !slot.loan.saved(self.link.state, &mut original) {
            return false;
        }
        let mut observed = [0; GROUP_WORDS];
        if !slot.quiesced {
            if !owned
                || !self.expected_packet(slot, &mut observed)
                || !self.set_enabled(slot, false)
                || !self.link.quiesce()
            {
                return false;
            }
            slot.quiesced = true;
        }
        if !self.connected() {
            return false;
        }
        // A retry after rearming may need only the final readback.
        if !slot.armed {
            if self.link.slot_config(false).is_none() {
                return false;
            }
            match self.link.wait_packet(false) {
                Poll::Exhausted(sample) => {
                    super::diagnostics::restore_timeout(self.link.io, sample);
                    return false;
                }
                Poll::Cancelled => return false,
                Poll::Matched => (),
            }
            if !self.write_packet(slot, &original) {
                return false;
            }
            if slot.loan.original_enabled(self.link.state) && !self.set_enabled(slot, true) {
                return false;
            }
        }
        self.expected_packet(slot, &mut observed)
            && slot.loan.finish(self.link.state, &observed, slot.armed)
    }

    pub fn return_slot(&self, slot: &mut Slot, owned: bool) -> bool {
        if slot.enable_only {
            if self.connected() && self.link.slot_config(true).is_some() {
                slot.loan.finish_missing(self.link.state, true);
            }
        } else {
            self.restore(slot, owned);
        }
        slot.loan.retire_if_changed(self.link.io.generation());
        !slot.loan.pending()
    }
}
