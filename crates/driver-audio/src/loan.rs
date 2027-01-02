// SPDX-License-Identifier: MIT
//! Packet restoration from drivers/audio/record_loan.hpp. A match describes
//! the expected record but grants no permission to access the hardware.
#![forbid(unsafe_code)]

const CLEAR: u8 = 0;
const MISSING: u8 = 1;
const COMPLETE: u8 = 2;

#[repr(C)]
pub struct Loan<const N: usize> {
    pub state: u8,
    pub original_enabled: bool,
    pub expected_enabled: bool,
    pub token: u32,
    pub original: [u32; N],
    pub expected: [u32; N],
}

// Whole-record assignment pulls in the freestanding memcpy, which uses
// XNU's reserved x18. Keep the bounded word updates out of line.
#[inline(never)]
fn copy_words<const N: usize>(target: &mut [u32; N], source: &[u32; N]) {
    for (out, &word) in target.iter_mut().zip(source) {
        if *out != word {
            *out = word;
        }
    }
}

impl<const N: usize> Loan<N> {
    pub fn pending(&self) -> bool {
        self.state != CLEAR
    }

    pub fn complete_for(&self, token: u32) -> bool {
        self.state == COMPLETE && token == self.token
    }

    pub fn capture(&mut self, token: u32, original: &[u32; N], enabled: bool) -> bool {
        if self.pending() {
            return false;
        }
        // The caller has already suspended the slot. Remember its prior flag.
        self.token = token;
        self.original_enabled = enabled;
        self.expected_enabled = false;
        copy_words(&mut self.original, original);
        copy_words(&mut self.expected, original);
        self.state = COMPLETE;
        true
    }

    pub fn note_missing(&mut self, token: u32) -> bool {
        if self.pending() {
            return false;
        }
        self.token = token;
        self.state = MISSING;
        true
    }

    pub fn original_enabled(&self, token: u32) -> bool {
        self.complete_for(token) && self.original_enabled
    }

    pub fn matches(&self, token: u32, observed: &[u32; N], enabled: bool) -> bool {
        self.complete_for(token) && enabled == self.expected_enabled && *observed == self.expected
    }

    pub fn saved(&self, token: u32, out: &mut [u32; N]) -> bool {
        if !self.complete_for(token) {
            return false;
        }
        copy_words(out, &self.original);
        true
    }

    pub fn report_word(&mut self, token: u32, index: usize, value: u32) -> bool {
        if !self.complete_for(token) || self.expected_enabled {
            return false;
        }
        let Some(word) = self.expected.get_mut(index) else {
            return false;
        };
        *word = value;
        true
    }

    pub fn report_enabled(&mut self, token: u32, enabled: bool) -> bool {
        if !self.complete_for(token) {
            return false;
        }
        self.expected_enabled = enabled;
        true
    }

    pub fn finish(&mut self, token: u32, observed: &[u32; N], enabled: bool) -> bool {
        if !self.matches(token, observed, enabled)
            || enabled != self.original_enabled
            || *observed != self.original
        {
            return false;
        }
        self.state = CLEAR;
        true
    }

    pub fn finish_missing(&mut self, token: u32, independently_enabled: bool) -> bool {
        if self.state != MISSING || self.token != token || !independently_enabled {
            return false;
        }
        self.state = CLEAR;
        true
    }

    pub fn retire_if_changed(&mut self, current: u32) -> bool {
        if !self.pending() || current == self.token {
            return false;
        }
        self.state = CLEAR;
        true
    }
}

#[cfg(test)]
mod tests;
