// SPDX-License-Identifier: MIT
//! Port of the mailbox and display property workloads in tests/drivers at 7c4949aa.
//! Keep the expected wire words independent of the production encoders.

use crate::clock::{Range, Rates};
use crate::{ffi, property, telemetry};
use core::mem::MaybeUninit;
use core::sync::atomic::AtomicBool;
use pectin_platform_mailbox_channel::{Simulated, clock, display};

// Each fixture checks the outbound words in the simulated DMA buffer and
// supplies its own firmware response before the matching FIFO completion.
fn scripted(respond: impl FnMut(&mut [u32]) -> bool) -> impl FnMut(&mut [u32]) -> bool {
    let channel = Simulated::new(respond);
    move |words| channel.send(words)
}

const REPLY: u32 = 0x8000_0000;
const SENTINEL: u32 = 0xcccc_cccc;

#[test]
fn queries() {
    let firmware = |words: &mut [u32]| {
        assert_eq!(words, [28, 0, 0x10002, 4, 0, 0, 0]);
        words[4] = REPLY | 4;
        words[5] = 0xc04171;
        true
    };
    let mut revision = [0; 7];
    assert!(property::single(
        &mut revision,
        0x10002,
        0,
        false,
        scripted(firmware)
    ));
    assert_eq!((revision[4], revision[5]), (REPLY | 4, 0xc04171));
    assert_eq!(
        property::request(0x10002, 0, 0, scripted(firmware)),
        Some([0xc04171, 0])
    );

    let mut rate = [0, 0, 0, 0, 0, 3, 2_400_000_000, 0, 0];
    assert!(property::single(
        &mut rate,
        0x38002,
        12,
        false,
        scripted(|words| {
            assert_eq!(words, [36, 0, 0x38002, 12, 12, 3, 2_400_000_000, 0, 0]);
            words[6] = 2_300_000_000;
            true
        })
    ));
    assert_eq!(rate[6], 2_300_000_000);

    let mut edid = [0; 40];
    edid[5] = 1;
    assert!(property::single(
        &mut edid,
        0x30020,
        4,
        false,
        scripted(|words| {
            assert_eq!(words.len(), 40);
            assert_eq!(words[..6], [160, 0, 0x30020, 136, 4, 1]);
            assert_eq!(words[6..], [0; 34]);
            words[38] = 0x1234_5678;
            true
        })
    ));
    assert_eq!(edid[38], 0x1234_5678);
}

#[test]
#[allow(
    unsafe_code,
    reason = "inspect the last fully published framebuffer across failed requests"
)]
fn framebuffers() {
    let mut screen = None;
    let mut diagnostic = None;
    for fault in 0..=4 {
        let mut calls = 0;
        let firmware = |words: &mut [u32]| {
            calls += 1;
            let h = if calls == 1 { 2160 } else { 1080 };
            #[rustfmt::skip]
            let wanted = [
                144, 0, 0x48003, 8, 8, 1920, 1080, 0x48004, 8, 8, 1920, h,
                0x48009, 8, 8, 0, 0, 0x48005, 4, 4, 32, 0x48006, 4, 4, 0,
                0x40001, 8, 4, 4096, 0, 0x40008, 4, 4, 0, 0, 0,
            ];
            assert_eq!(words, wanted);
            words[1] = REPLY;
            words[4] = REPLY | 8;
            words[27] = REPLY | 8;
            words[28] = 0xc010_0000;
            words[29] = h * 7680;
            words[33] = 7680;
            if calls == 1 {
                match fault {
                    1 => return false,
                    2 => words[28] = 0xc000_0000,
                    3 => words[29] = 0,
                    4 => words[33] = 0,
                    _ => {}
                }
            }
            true
        };
        let fb = display::framebuffer(1920, 1080, 32, true, scripted(firmware), |report| {
            diagnostic = Some(report)
        })
        .unwrap();
        assert_eq!(calls, if fault == 0 { 1 } else { 2 });
        assert_eq!((fb.address, fb.pitch), (0x100000, 7680));
        assert_eq!((fb.width, fb.height, fb.depth), (1920, 1080, 32));
        assert_eq!(fb.virtual_height, if fault == 0 { 2160 } else { 1080 });
        assert_eq!(fb.size, fb.virtual_height * fb.pitch);
        let diag = diagnostic.take().unwrap();
        assert_eq!(diag.double_buffer, u32::from(fault == 0));
        assert_eq!((diag.base, diag.success), (0xc010_0000, 1));
        screen = Some(fb);
    }

    // Pi 500+ echoed depth 32 at 1080p even with a 3840-byte pitch.
    let mut screen = MaybeUninit::new(screen.unwrap());
    let mut accepts = |depth, pitch, bytes| {
        let result = display::framebuffer(
            1920,
            1080,
            32,
            false,
            scripted(|words| {
                words[20] = depth;
                words[28] = 0x3f80_0000;
                words[29] = bytes;
                words[33] = pitch;
                true
            }),
            |_| {},
        );
        let published = ffi::publish(result, Some(&mut screen));
        if !published {
            // SAFETY: The initialized screen is only replaced with another complete record.
            let previous = unsafe { screen.assume_init_ref() };
            assert_eq!(previous.address, 0x100000);
        }
        published
    };
    assert!(!accepts(32, 3840, 4_147_200));
    assert!(!accepts(16, 7680, 8_294_400));
    assert!(!accepts(32, 7680, 8_294_399));
    assert!(!accepts(32, 7681, 7681 * 1080));
    assert!(accepts(32, 7744, 7744 * 1080));

    let mut count = 0;
    let failed = display::framebuffer(
        640,
        480,
        32,
        false,
        scripted(|words| {
            count += 1;
            words[1] = REPLY | 1;
            false
        }),
        |report| diagnostic = Some(report),
    );
    assert!(!ffi::publish(failed, Some(&mut screen)));
    let diag = diagnostic.unwrap();
    assert_eq!((count, diag.success, diag.response), (1, 0, REPLY | 1));
    // SAFETY: The failed publication left the initialized record intact.
    let previous = unsafe { screen.assume_init_ref() };
    assert_eq!(previous.width, 1920);
}

#[test]
fn selection() {
    for bad in 0..4 {
        let mut calls = 0;
        let mut restored = false;
        let ok = display::blank_selected(
            1,
            true,
            scripted(|words| {
                calls += 1;
                assert_eq!((words.len(), words[3], words[4]), (7, 4, 4));
                if calls == 1 {
                    assert_eq!((words[2], words[5]), (0x48013, 1));
                } else if words[2] == 0x48013 {
                    restored = words[5] == 0;
                } else {
                    assert_eq!((words[2], words[5]), (0x40002, 1));
                }
                words[4] = if calls == bad { 4 } else { REPLY | 4 };
                true
            }),
        );
        assert_eq!(ok, bad == 0);
        assert!(restored);
        assert_eq!(calls, if bad == 1 { 2 } else { 3 });
    }
}

fn throttled(hot: bool, milli_c: u32) -> bool {
    let change = telemetry::transition(
        0,
        &AtomicBool::new(hot),
        scripted(|words| {
            assert_eq!((words.len(), words[2], words[5]), (8, 0x30006, 0));
            words[1] = REPLY;
            words[4] = REPLY | 8;
            words[6] = milli_c;
            true
        }),
    );
    if let Some((sample, next)) = change {
        assert_eq!(sample, milli_c);
        assert_ne!(next, hot);
        next
    } else {
        hot
    }
}

#[test]
fn clock_policy() {
    let arm = Range {
        low: 600_000_000,
        high: 2_800_000_000,
    };
    let v3d = Range {
        low: 400_000_000,
        high: 950_000_000,
    };
    let rates = |arm, v3d| Rates { arm, v3d };
    let pair = |r: Rates| (r.arm, r.v3d);
    let zero = rates(0, 0);
    let mut p = zero.requested(arm, v3d, zero, true);
    assert_eq!(pair(p), (2_800_000_000, 950_000_000));
    assert!(!throttled(false, 81_999) && throttled(false, 82_000));
    assert!(throttled(true, 72_001) && !throttled(true, 72_000));
    assert_eq!(
        pair(p.writes(true, false, true, true)),
        (2_400_000_000, 800_000_000)
    );
    p = p.requested(arm, v3d, rates(2700, 0), false);
    assert_eq!(pair(p.writes(true, true, true, true)), (0, 800_000_000));
    assert_eq!(
        pair(p.writes(false, false, true, false)),
        (2_700_000_000, 0)
    );
    assert_eq!(p.writes(false, false, true, true).v3d, 950_000_000);
    p = p.requested(arm, v3d, rates(1, 650), false);
    assert_eq!(
        pair(p.writes(true, false, true, true)),
        (600_000_000, 650_000_000)
    );
    p = p.requested(arm, v3d, rates(u32::MAX, u32::MAX), false);
    assert_eq!(pair(p), (2_800_000_000, 950_000_000));
    p = zero.requested(arm, v3d, rates(1800, 780), true);
    assert_eq!(
        pair(p.writes(true, false, true, true)),
        (1_800_000_000, 780_000_000)
    );
    let missing = Range { low: 0, high: 0 };
    let p = zero.requested(missing, missing, zero, true);
    assert_eq!(pair(p), (0, 0));
    assert_eq!(
        p.requested(missing, missing, rates(0, u32::MAX), false).v3d,
        u32::MAX
    );
}

// Both callers start with a fully initialized sentinel. The real publication
// helper can only leave it unchanged or replace it with an initialized word.
#[allow(
    unsafe_code,
    reason = "inspect initialized output after conditional publication"
)]
fn acknowledged(result: Option<u32>, state: bool) -> (bool, u32) {
    let mut actual = MaybeUninit::new(SENTINEL);
    let ok = ffi::publish(result, (!state).then_some(&mut actual));
    // SAFETY: Neither branch of publish can deinitialize this word.
    (ok, unsafe { actual.assume_init() })
}

#[test]
fn display_clocks() {
    for id in 0..32 {
        let result = clock::request(
            0x30002,
            id,
            0,
            0,
            scripted(|words| {
                assert_eq!((words.len(), words[2], words[5]), (8, 0x30002, id));
                words[1] = REPLY;
                words[4] = 0;
                words[6] = 648_000_000;
                true
            }),
        );
        let display = matches!(id, 13 | 14 | 16);
        assert_eq!(clock::display(id), display);
        assert_eq!(
            acknowledged(result, false),
            (!display, if display { SENTINEL } else { 648_000_000 })
        );
    }

    for id in [13, 14, 16] {
        for tag in [0x30002, 0x30004, 0x38002, 0x38001] {
            let rate = tag == 0x38002;
            let state = tag == 0x38001;
            let requested = if rate { 148_500_000 } else { u32::from(state) };
            for fault in 0..=14 {
                let mut calls = 0;
                let result = clock::request(
                    tag,
                    id,
                    requested,
                    1,
                    scripted(|w| {
                        calls += 1;
                        let end = w.len() - 1;
                        assert_eq!(w.len(), if rate { 9 } else { 8 });
                        assert_eq!(w[..3], [4 * w.len() as u32, 0, tag]);
                        assert_eq!(w[3], if rate { 12 } else { 8 });
                        assert_eq!(
                            w[4],
                            if rate {
                                12
                            } else if state {
                                8
                            } else {
                                4
                            }
                        );
                        assert_eq!((w[5], w[6], w[end]), (id, requested, 0));
                        if rate {
                            assert_eq!(w[7], 1);
                        }
                        w[1] = REPLY;
                        w[4] = REPLY | 8;
                        w[6] = if rate || state {
                            requested
                        } else {
                            648_000_000
                        };
                        match fault {
                            1 => return false,
                            2 => w[0] -= 4,
                            3 => w[1] |= 1,
                            4 => w[2] += 1,
                            5 => w[3] -= 1,
                            6 => w[4] = 8,
                            7 => w[4] -= 1,
                            8 => w[5] = 0,
                            9 => w[5] += 1,
                            10 => w[end] = 1,
                            11 => w[6] = 0,
                            12 => w[6] = if state { 3 } else { 148_499_999 },
                            13 => w[4] = REPLY | 20,
                            14 => w[6] = if state { 0x8000_0001 } else { 120_000_000 },
                            _ => {}
                        }
                        true
                    }),
                );
                let (ok, actual) = acknowledged(result, state);
                assert_eq!(calls, 1);
                assert_eq!(ok, fault == 0 || fault > 12 || (fault == 12 && !state));
                let expected = match fault {
                    _ if !ok || state => SENTINEL,
                    12 => 148_499_999,
                    14 => 120_000_000,
                    _ if rate => requested,
                    _ => 648_000_000,
                };
                assert_eq!(actual, expected);
            }
        }
    }
    assert!(
        clock::request(
            0x38001,
            13,
            0,
            0,
            scripted(|w| {
                assert_eq!((w.len(), w[6]), (8, 0));
                w[1] = REPLY;
                w[4] = REPLY | 8;
                true
            })
        )
        .is_some()
    );
}

#[test]
#[allow(
    unsafe_code,
    reason = "inspect initialized EDID bytes after conditional publication"
)]
fn edid() {
    let payload: [u8; 128] = core::array::from_fn(|i| i as u8);
    for block in [0, 1, 255] {
        for length in 0..=140 {
            for fault in 0..9 {
                let calls = core::cell::Cell::new(0);
                let mut bytes = [MaybeUninit::new(0xca); 128];
                let firmware = |w: &mut [u32]| {
                    calls.set(calls.get() + 1);
                    assert_eq!(w.len(), 40);
                    assert_eq!(w[..7], [160, 0, 0x30020, 136, 4, block, 0]);
                    assert_eq!(w[39], 0);
                    w[1] = REPLY;
                    w[4] = REPLY | length;
                    for (word, chunk) in w[7..39].iter_mut().zip(payload.as_chunks::<4>().0) {
                        *word = u32::from_le_bytes(*chunk);
                    }
                    match fault {
                        1 => return false,
                        2 => w[5] += 1,
                        3 => w[6] += 1,
                        4 => w[2] += 1,
                        5 => w[39] += 1,
                        6 => w[3] -= 1,
                        7 => w[1] |= 1,
                        8 => w[4] = length,
                        _ => {}
                    }
                    true
                };
                assert!(!display::edid(block, None, scripted(firmware)));
                assert_eq!(calls.get(), 0);
                let ok = display::edid(block, Some(&mut bytes), scripted(firmware));
                assert_eq!(calls.get(), 1);
                assert_eq!(ok, fault == 0 && length >= 136);
                // SAFETY: edid either leaves the sentinel or writes a complete array.
                let actual = bytes.map(|byte| unsafe { byte.assume_init() });
                assert_eq!(actual, if ok { payload } else { [0xca; 128] });
            }
        }
    }
}
