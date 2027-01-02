//! CYW43455 H4 and locked serial operations from tests/drivers/bluetooth_host_test.cpp at 5004ecd4.

mod worker;

use crate::h4::{ChipReports, H4Commands, H4Receive};
use crate::port::{Channel, Effects, Port};
use crate::ring::{RX, Ring, TX};
use crate::session::Session;
use core::cell::Cell;
use core::mem::MaybeUninit;
use std::vec;
use std::vec::Vec;

const QUERY: &[u8] = &[1, 0x79, 0xfc, 0];
const RESPONSE: &[u8] = &[4, 14, 10, 1, 0x79, 0xfc, 0, 0x6b, 9, 8, 7, 6, 5];
const MAPPED: &[u8] = &[4, 14, 10, 1, 0x79, 0xfc, 0, 0x5c, 9, 8, 7, 6, 5];
const CANCEL: &[u8] = &[1, 0x0e, 0x20, 0];
const DONE: &[u8] = &[4, 14, 4, 1, 0x0e, 0x20, 0];
const RESET: &[u8] = &[1, 3, 12, 0];

// This UART accepts every write and offers the current input fragment one byte at a time.
struct Uart<'a> {
    input: Cell<&'a [u8]>,
}

impl Effects for Uart<'_> {
    fn status(&self) -> u32 {
        if self.input.get().is_empty() {
            0x20
        } else {
            0x21
        }
    }

    fn receive(&self) -> u8 {
        let (&byte, rest) = self.input.get().split_first().unwrap();
        self.input.set(rest);
        byte
    }

    fn transmit(&self, _: u8) {}
    fn now(&self) -> u64 {
        0
    }
    fn wake(&self, _: Channel) {}
    fn account(&self, _: bool) {}
    fn probe(&self, _: u16) {}
    fn select_client(&self, _: bool) {}
}

struct Link<'a> {
    port: Port<'a>,
    output: Vec<u8>,
    last_io: u64,
}

fn with_link(run: impl FnOnce(&mut Link<'_>)) {
    let mut rx = [MaybeUninit::uninit(); RX];
    let mut tx = [MaybeUninit::uninit(); TX];
    let mut rx_cursors = [0; 3];
    let mut tx_cursors = [0; 3];
    let port = Port {
        rx: Ring::empty(&mut rx, &mut rx_cursors),
        tx: Ring::empty(&mut tx, &mut tx_cursors),
        flags: &mut 0,
        last_rx: &mut 0,
        deliver: &mut false,
        receiver: &mut H4Receive {
            data: Default::default(),
            packet: [0; 258],
            used: 0,
            passthrough: 0,
        },
        sent: &mut H4Commands::default(),
        reports: &mut ChipReports::default(),
        packet: &mut [0; 264],
        used: &mut 0,
        session: &mut Session {
            acquired: true,
            active: true,
            ..Session::default()
        },
    };
    run(&mut Link {
        port,
        output: Vec::new(),
        last_io: 0,
    });
}

impl Link<'_> {
    fn send(&mut self, mut packet: &[u8]) {
        let uart = Uart {
            input: Cell::new(&[]),
        };
        while !packet.is_empty() {
            let sent = self.port.enqueue(&uart, packet, false).count as usize;
            packet = &packet[sent..];
            while self.port.tx.count() != 0 {
                self.port.service(&uart, false, true, &mut self.last_io);
            }
        }
    }

    fn read(&mut self, packet: &[u8]) {
        let uart = Uart {
            input: Cell::new(packet),
        };
        while !uart.input.get().is_empty() {
            self.port.service(&uart, false, true, &mut self.last_io);
            let count = self.port.rx.count() as usize;
            if count != 0 {
                let mut bytes = vec![MaybeUninit::new(0); count];
                self.port.dequeue(&mut bytes, 0, false);
                #[allow(unsafe_code, reason = "Read initialized serial output")]
                // SAFETY: All slots start initialized and dequeue only writes individual bytes.
                let received = unsafe { bytes.assume_init_ref() };
                self.output.extend_from_slice(received);
            }
        }
    }
}

#[test]
fn fragmented_chip_reply() {
    for split in 0..RESPONSE.len() {
        with_link(|link| {
            link.send(&[1, 0x79]);
            assert_eq!(link.port.reports.queries, 0);
            link.send(&[0xfc, 0]);
            link.read(&RESPONSE[..split]);
            assert!(link.output.is_empty());
            assert_eq!(link.port.reports.replies, 0);
            link.read(&RESPONSE[split..]);
            let counts = &link.port.reports;
            assert_eq!((counts.queries, counts.replies), (1, 1));
            assert_eq!(link.output, MAPPED);
            assert_eq!((counts.chip, counts.length), (0x6b, 10));
            assert_eq!((counts.substituted, counts.status), (0, 0));

            link.output.clear();
            link.read(&RESPONSE[..split]);
            link.port.receiver.clear(); // The chip went silent mid-event.
            link.read(RESPONSE);
            assert_eq!(link.output, MAPPED);
            assert_eq!(link.port.reports.replies, 2);
        });
    }
}

#[test]
fn opaque_data_payloads() {
    for (kind, maximum) in [(2, 65_535), (3, 255), (5, 16_383)] {
        for length in [0, 1, 17, 255, maximum] {
            with_link(|link| {
                let mut packet = vec![kind, 0x79, 0xfc, length as u8];
                if kind != 3 {
                    packet.push((length >> 8) as u8);
                }
                packet.extend(QUERY.iter().chain(RESPONSE.iter().cycle()).take(length));
                link.read(&packet);
                link.send(&packet);
                assert_eq!(link.output, packet);
                assert_eq!(
                    (link.port.reports.queries, link.port.reports.replies),
                    (0, 0)
                );
                link.output.clear();
                link.send(QUERY);
                link.read(RESPONSE);
                assert_eq!(
                    (link.port.reports.queries, link.port.reports.replies),
                    (1, 1)
                );
                assert_eq!(link.output, MAPPED);
            });
        }
    }
}

#[test]
fn event_lengths_and_failed_queries() {
    for code in [14, 15, 255] {
        for length in 0..=255 {
            with_link(|link| {
                let mut packet = vec![4, code, length];
                packet.extend(RESPONSE.iter().cycle().take(usize::from(length)));
                link.read(&packet);
                assert_eq!(link.output, packet);
                assert_eq!(link.port.reports.replies, 0);
                link.output.clear();
                link.read(RESPONSE);
                assert_eq!(link.output, MAPPED);
                assert_eq!(link.port.reports.replies, 1);
            });
        }
    }
    with_link(|link| {
        link.send(&[1, 3, 12, 4, 1, 0x79, 0xfc, 0]);
        assert_eq!(link.port.reports.queries, 0);
        link.send(&[1, 0x79]);
        *link.port.sent = H4Commands::default();
        link.send(QUERY);
        link.read(&[4, 14, 4, 1, 0x79, 0xfc, 1]);
        let counts = &link.port.reports;
        assert_eq!(
            (counts.queries, counts.replies, counts.substituted),
            (1, 1, 1)
        );
        assert_eq!((counts.status, counts.length, counts.chip), (1, 4, 0));
        assert_eq!(
            link.output,
            [4, 14, 10, 1, 0x79, 0xfc, 0, 0x5c, 0, 0, 0, 0, 0]
        );
    });
}

#[test]
fn cancel_replies() {
    let connected: &[u8] = &[
        4, 0x3e, 19, 1, 0, 0x40, 0, 0, 0, 1, 2, 3, 4, 5, 6, 12, 0, 0, 0, 72, 0, 0,
    ];
    with_link(|link| {
        link.send(CANCEL);
        link.read(DONE);
        assert_eq!(link.output, DONE);
        assert_eq!(link.port.reports.withheld, 0);

        // An unsolicited reply arrives immediately after connection.
        link.output.clear();
        link.read(connected);
        link.read(DONE);
        assert_eq!(link.output, connected);
        assert_eq!(link.port.reports.withheld, 1);

        // A connection can also arrive while a cancel is outstanding.
        link.output.clear();
        link.send(CANCEL);
        link.read(connected);
        link.read(DONE);
        assert_eq!(link.output, [connected, DONE].concat());
        assert_eq!(link.port.reports.withheld, 1);

        // A reset closes outstanding commands. Other replies still pass.
        link.output.clear();
        link.send(CANCEL);
        link.send(RESET);
        link.read(&[4, 14, 4, 1, 3, 12, 0]);
        link.read(DONE);
        assert_eq!(link.output, [4, 14, 4, 1, 3, 12, 0]);
        assert_eq!(link.port.reports.withheld, 2);
        assert_eq!(
            (link.port.reports.cancels, link.port.reports.cancel_replies),
            (3, 4)
        );
    });
}

fn completion(status: u8, kind: u8) -> Vec<u8> {
    let length = if kind == 1 { 19 } else { 31 };
    let mut packet = vec![4, 0x3e, length, kind, status];
    packet.resize(3 + usize::from(length), 0);
    packet
}

#[test]
fn connection_completions() {
    for kind in [1, 0x0a] {
        let connected = completion(0, kind);
        let cancelled = completion(2, kind);
        // Recorded order of cancel, new attempt, scan, connection, two unsolicited
        // messages, then the next connection attempt.
        let mut attempt = [0; 29];
        attempt[..4].copy_from_slice(&[1, 0x0d, 0x20, 25]);
        let attempting: &[u8] = &[4, 15, 4, 0, 1, 0x0d, 0x20];
        let scan = [1, 0x0c, 0x20, 2, 1, 0];
        let scanning: &[u8] = &[4, 14, 4, 1, 0x0c, 0x20, 0];
        with_link(|link| {
            link.send(CANCEL);
            link.read(DONE);
            link.read(&cancelled);
            link.send(&attempt);
            link.read(attempting);
            link.send(&scan);
            link.read(scanning);
            link.read(&connected);
            link.read(DONE);
            link.read(&cancelled);
            link.send(&attempt);
            link.read(attempting);
            link.read(&connected);
            assert_eq!(
                link.output,
                [
                    DONE, &cancelled, attempting, scanning, &connected, attempting, &connected
                ]
                .concat()
            );
            assert_eq!(
                (
                    link.port.reports.withheld,
                    link.port.reports.completions_withheld
                ),
                (1, 1)
            );

            // Only one completion per withheld reply. A later cancel gets both messages.
            link.output.clear();
            link.read(&cancelled);
            link.send(CANCEL);
            link.read(DONE);
            link.read(&cancelled);
            assert_eq!(
                link.output,
                [cancelled.as_slice(), DONE, &cancelled].concat()
            );
            assert_eq!(link.port.reports.completions_withheld, 1);
        });

        // macOS cancels before the second message. It may belong to that cancel.
        for replied in [false, true] {
            with_link(|link| {
                link.read(DONE);
                link.send(CANCEL);
                if replied {
                    link.read(DONE);
                }
                link.read(&cancelled);
                if replied {
                    assert_eq!(link.output, [DONE, &cancelled].concat());
                } else {
                    assert_eq!(link.output, cancelled);
                }
                assert_eq!(
                    (
                        link.port.reports.withheld,
                        link.port.reports.completions_withheld
                    ),
                    (1, 0)
                );
            });
        }

        // A reset or another connection attempt's end stops the wait.
        with_link(|link| {
            link.read(DONE);
            link.send(RESET);
            link.read(&cancelled);
            assert_eq!(link.output, cancelled);
            link.output.clear();
            link.read(DONE);
            link.read(&connected);
            link.read(&cancelled);
            assert_eq!(link.output, [connected.as_slice(), &cancelled].concat());
            assert_eq!(link.port.reports.completions_withheld, 0);
        });
    }

    // Unrelated LE events pass through while a completion is due, and immediately otherwise.
    let report: &[u8] = &[4, 0x3e, 5, 2, 2, 0x0e, 0x20, 0];
    let query: &[u8] = &[4, 0x3e, 5, 0x79, 0x79, 0xfc, 0, 0];
    let empty: &[u8] = &[4, 0x3e, 0];
    let one: &[u8] = &[4, 0x3e, 1, 1];
    with_link(|link| {
        link.read(&report[..4]);
        assert_eq!(link.output.len(), 4);
        link.read(&report[4..]);
        link.read(DONE);
        link.read(report);
        link.read(query);
        link.read(empty);
        link.read(one);
        let expected = [report, report, query, empty, one].concat();
        assert_eq!(link.output, expected);
        assert!(link.port.receiver.idle());
        assert_eq!(link.port.reports.replies, 0);
        link.read(&completion(2, 1));
        assert_eq!(link.output, expected);
        assert_eq!(link.port.reports.completions_withheld, 1);
    });

    // A reset in the middle of a held event must preserve its bytes.
    with_link(|link| {
        link.read(DONE);
        let cancelled = completion(2, 1);
        link.read(&cancelled[..9]);
        link.send(RESET);
        link.read(&cancelled[9..]);
        assert_eq!(link.output, cancelled);
        assert!(link.port.receiver.idle());
    });
}
