// SPDX-License-Identifier: MIT
//! Forced late rejections from tests/drivers/hdmi_kms_notify_test.cpp at 521ceb41.

use crate::link::apertures::Mapper;
use crate::link::completion::ModeSetResult;
use crate::link::drive::{Engine, Target, Values};
use crate::link::prepare::{Draft, Session, prepare};
use crate::link::{AviImage, Plan, make_plan, metadata};
use crate::modes::{Detail, Timing};
use core::cell::Cell;
use core::mem::MaybeUninit;
use pectin_platform_mailbox_channel::{Mailbox, Reply};

const MODE: Timing = Timing {
    width: 1920,
    height: 1080,
    refresh: 60_000,
    detail: Detail {
        h_blank: 280,
        h_fp: 88,
        h_sw: 44,
        v_blank: 45,
        v_fp: 4,
        v_sw: 5,
        pclk_hz: 148_500_000,
    },
    flags: 4 | 8,
    vic: 16,
    preferred: false,
    hdr_peak: 0,
};

#[derive(Clone, Copy, PartialEq)]
enum Failure {
    Avi,
    Plan,
    Profile,
}

#[derive(Default)]
struct Board {
    shared: [Cell<bool>; 3],
    ports: [[Cell<bool>; 7]; 2],
    chip: u32,
    held: Cell<bool>,
    locks: Cell<u32>,
    unlocks: Cell<u32>,
}

struct Guard<'a> {
    board: &'a Board,
    failure: Failure,
    injected: Cell<bool>,
}

impl Board {
    fn lock(&self, failure: Failure) -> Guard<'_> {
        assert!(!self.held.replace(true));
        self.locks.set(self.locks.get() + 1);
        Guard {
            board: self,
            failure,
            injected: Cell::new(false),
        }
    }
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        assert!(self.board.held.replace(false));
        self.board.unlocks.set(self.board.unlocks.get() + 1);
    }
}

impl Mapper for Guard<'_> {
    type Window = Cell<bool>;

    fn shared(&self) -> &[Self::Window; 3] {
        &self.board.shared
    }

    fn ports(&self) -> &[[Self::Window; 7]; 2] {
        &self.board.ports
    }

    fn chip_id(&self) -> u32 {
        assert!(self.board.held.get());
        self.board.chip
    }

    fn valid(&self, window: &Self::Window) -> bool {
        window.get()
    }

    fn map(&self, window: &Self::Window) -> bool {
        assert!(self.board.held.get());
        window.set(true);
        true
    }
}

impl Mailbox for Board {
    fn exchange(&self, _: &mut [u32]) -> Reply {
        panic!("failed validation reached clock requests")
    }
}

impl Session for Guard<'_> {
    fn enabled(&self) -> bool {
        assert!(self.board.held.get());
        true
    }

    fn avi(&self, timing: &Timing) -> Option<AviImage> {
        assert!(self.board.held.get());
        if self.failure == Failure::Avi {
            self.injected.set(true);
            return None;
        }
        metadata(
            timing.width,
            timing.height,
            timing.vic,
            timing.hdr_peak != 0,
        )
    }

    fn plan(&self, hz: u32) -> Plan {
        assert!(self.board.held.get());
        self.injected.set(true);
        if self.failure == Failure::Profile {
            let mut plan = make_plan(hz).unwrap();
            plan.profile = 3;
            return plan;
        }
        assert!(self.failure == Failure::Plan);
        Plan::default()
    }
}

// The original fills all 52 bytes with 0xff, including the two C++ booleans.
// Never interpret that sentinel as a Rust boolean.
#[repr(align(4))]
struct Report([u8; 52]);

impl Report {
    #[allow(
        unsafe_code,
        reason = "Borrow the poisoned result as uninitialized storage"
    )]
    fn storage(&mut self) -> &mut MaybeUninit<ModeSetResult> {
        const {
            assert!(size_of::<ModeSetResult>() == 52 && align_of::<ModeSetResult>() == 4);
        }
        // SAFETY: The aligned byte array is exclusively borrowed and large enough.
        // ModeSetResult has no padding, so every byte remains initialized.
        unsafe { &mut *self.0.as_mut_ptr().cast() }
    }
}

#[test]
fn late_rejections() {
    for chip in [0x53, 0x54] {
        for port in [0, 1] {
            let board = Board {
                chip,
                ..Board::default()
            };
            let mut engine = Engine::default();
            for fault in [Failure::Avi, Failure::Plan, Failure::Profile] {
                board.locks.set(0);
                board.unlocks.set(0);
                let mut out = Report([0xff; 52]);
                let mut target = Target {
                    address: 0x1_0000_0000,
                    stride: 7680,
                    slot: 0x600,
                    hdmi: true,
                    scdc: true,
                    ..Target::default()
                };
                {
                    let guard = board.lock(fault);
                    let mut draft = Draft {
                        timing: &MODE,
                        target: &mut target,
                        values: &mut Values::default(),
                        result: out.storage(),
                    };
                    let accepted =
                        prepare(Some(&mut engine), &guard, &board, port, &mut draft, None);
                    assert!(accepted.is_none(), "unexpected programming notification");
                    assert!(guard.injected.get());
                }
                assert!(!board.held.get());
                assert_eq!((board.locks.get(), board.unlocks.get()), (1, 1));
                assert_eq!(out.0, [0; 52]);
            }
        }
    }
}
