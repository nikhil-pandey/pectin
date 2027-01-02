// SPDX-License-Identifier: MIT
//! UARTA worker scenarios from tests/drivers/bluetooth_port_test.cpp and
//! bluetooth_mock/vma2_kpi.hpp at d98e877e. A simulated wait yields to the
//! script. Each ordinary unlock advances time and refills the FIFO.
use super::{MAPPED, QUERY, RESET, RESPONSE, with_link};
use crate::h4::ChipReports;
use crate::port::{Channel, Effects, Port, Work};
use crate::ring::RX;
use crate::session::Session;
use crate::worker::{self, Device, Locked, SUCCESS, Wait};
use core::cell::{Cell, RefCell};
use core::mem::MaybeUninit;
use std::collections::VecDeque;
use std::vec;
use std::vec::Vec;

const RESET_REPLY: &[u8] = &[4, 14, 4, 1, 3, 12, 0];

#[derive(Default)]
struct Chip {
    waiting: VecDeque<u8>,
    fifo: VecDeque<u8>,
    command: Vec<u8>,
    resets: u32,
    queries: u32,
    confused: u32,
    cts: bool,
    pause_after: usize,
}

impl Chip {
    fn receive(&mut self, byte: u8) {
        self.command.push(byte);
        if self.command[0] != 1 {
            self.confused += 1;
            self.command.clear();
            return;
        }
        if self.command.len() < 4 || self.command.len() < 4 + usize::from(self.command[3]) {
            return;
        }
        if self.command == RESET {
            self.resets += 1;
            self.waiting.extend(RESET_REPLY);
        } else if self.command == QUERY {
            self.queries += 1;
            self.waiting.extend(RESPONSE);
        }
        self.command.clear();
    }
}

struct Model<'a, 'p> {
    port: RefCell<&'a mut Port<'p>>,
    chip: RefCell<Chip>,
    irq: bool,
    pending: Cell<bool>,
    process: Cell<&'static [u8]>,
    bluetool: Cell<bool>,
    held: Cell<bool>,
    irq_held: Cell<bool>,
    ns: &'a Cell<u64>,
}

fn with_port<T>(ns: &Cell<u64>, irq: bool, run: impl FnOnce(&Model<'_, '_>) -> T) -> T {
    let mut result = None;
    with_link(|link| {
        *link.port.session = Session::default();
        // Original mock starts with TX empty and low water and RX empty.
        *link.port.flags = 0x0608_0000;
        let model = Model {
            port: RefCell::new(&mut link.port),
            chip: RefCell::new(Chip {
                cts: true,
                ..Chip::default()
            }),
            irq,
            pending: Cell::new(false),
            process: Cell::new(b"bluetoothd"),
            bluetool: Cell::new(false),
            held: Cell::new(false),
            irq_held: Cell::new(false),
            ns,
        };
        result = Some(run(&model));
    });
    result.unwrap()
}

impl Model<'_, '_> {
    fn send(&self, bytes: &[u8]) {
        self.chip.borrow_mut().waiting.extend(bytes);
    }

    fn advance(&self) {
        let mut chip = self.chip.borrow_mut();
        while chip.fifo.len() < 32 {
            let Some(byte) = chip.waiting.pop_front() else {
                break;
            };
            chip.fifo.push_back(byte);
        }
        self.ns.set(self.ns.get() + 100_000);
    }

    fn work(&self) {
        for _ in 0..4 {
            let mut last_io = self.now();
            while worker::step(self, &mut last_io) {}
            self.advance();
        }
    }

    fn open(&self, process: &'static [u8]) {
        self.process.set(process);
        assert_eq!(worker::acquire(self, false, &mut [0; 32]), SUCCESS);
        assert_eq!(worker::execute(self, 5, 1), SUCCESS);
    }

    fn close(&self) {
        assert_eq!(worker::execute(self, 5, 0), SUCCESS);
        assert_eq!(worker::release(self), SUCCESS);
    }

    fn write(&self, bytes: &[u8]) {
        let mut count = 0;
        assert_eq!(worker::enqueue(self, bytes, &mut count, false), SUCCESS);
        assert_eq!(count as usize, bytes.len());
    }

    fn read(&self, most: usize) -> Vec<u8> {
        let mut bytes = vec![MaybeUninit::new(0); most];
        let mut count = 0;
        assert_eq!(worker::dequeue(self, &mut bytes, &mut count, 0), SUCCESS);
        #[allow(unsafe_code, reason = "read the initialized serial output")]
        // SAFETY: All slots started initialized and the port writes only bytes.
        let data = unsafe { bytes.assume_init_ref() };
        data[..count as usize].to_vec()
    }
}

impl Effects for Model<'_, '_> {
    fn status(&self) -> u32 {
        let chip = self.chip.borrow();
        u32::from(!chip.fifo.is_empty()) | if chip.cts { 0x60 } else { 0 }
    }
    fn receive(&self) -> u8 {
        self.chip.borrow_mut().fifo.pop_front().unwrap_or(0)
    }
    fn transmit(&self, byte: u8) {
        let mut chip = self.chip.borrow_mut();
        chip.receive(byte);
        if chip.pause_after != 0 {
            chip.pause_after -= 1;
            if chip.pause_after == 0 {
                chip.cts = false;
            }
        }
    }
    fn now(&self) -> u64 {
        self.ns.get() / 1000
    }
    fn wake(&self, _: Channel) {}
    fn account(&self, _: bool) {}
    fn probe(&self, _: u16) {}
    fn select_client(&self, value: bool) {
        self.bluetool.set(value)
    }
}

struct Guard<'a, 'b, 'p> {
    model: &'a Model<'b, 'p>,
    blocked: bool,
}

impl Drop for Guard<'_, '_, '_> {
    fn drop(&mut self) {
        assert!(self.model.held.replace(false));
        if !self.blocked {
            self.model.advance();
        }
    }
}

impl Locked for Guard<'_, '_, '_> {
    fn with_port<T>(&mut self, work: impl FnOnce(&mut Port<'_>) -> T) -> T {
        work(&mut self.model.port.borrow_mut())
    }

    fn interrupted(&mut self, _: Wait) -> bool {
        panic!("nonblocking serial request slept");
    }

    fn poll(&mut self, _: u64) -> bool {
        self.blocked = true;
        false
    }
}

impl Device for Model<'_, '_> {
    fn lock(&self) -> impl Locked {
        assert!(!self.held.replace(true));
        Guard {
            model: self,
            blocked: false,
        }
    }
    fn process(&self, name: &mut [u8; 32]) {
        let process = self.process.get();
        name[..process.len()].copy_from_slice(process);
    }
    fn bluetool(&self) -> bool {
        self.bluetool.get()
    }
    fn irq(&self) -> bool {
        self.irq
    }
    fn wake_worker(&self) {
        assert!(!self.irq_held.replace(true));
        self.pending.set(true);
        assert!(self.irq_held.replace(false));
    }
    fn wake_acquire(&self) {}
    fn interrupt(&self, work: Work) -> bool {
        assert!(!self.irq_held.replace(true));
        let mut pending = self.pending.get();
        let wait = worker::arm(&mut pending, work, self, |_| {});
        self.pending.set(pending);
        assert!(self.irq_held.replace(false));
        !wait
    }
    fn publish(&self, _: &ChipReports, _: bool) {}
}

fn acl(length: u16) -> Vec<u8> {
    let [lo, hi] = length.to_le_bytes();
    let mut bytes = vec![2, 0x0b, 0x20, lo, hi];
    bytes.extend((0..length).map(|i| (i * 7) as u8));
    bytes
}

fn reopen(ns: &Cell<u64>, irq: bool) -> bool {
    let packet = acl(600);
    let mut failed = 0;
    let mut unknown = 0;
    for heard in 1..packet.len() {
        with_port(ns, irq, |p| {
            p.open(b"bluetoothd");
            p.work();
            p.send(&packet[..heard]);
            p.work();
            p.close();
            p.send(&packet[heard..]);
            p.work();
            ns.set(ns.get() + 1_000_000_000);
            p.open(b"bluetoothd");
            p.write(RESET);
            p.work();
            let mut seen = p.read(RX);
            p.write(QUERY);
            p.work();
            seen.extend(p.read(RX));
            if seen != [RESET_REPLY, MAPPED].concat() {
                failed += 1;
            }
            if seen.windows(RESPONSE.len()).any(|part| part == RESPONSE) {
                unknown += 1;
            }
        });
    }
    if failed != 0 {
        std::println!(
            "{failed} of {} cuts fail, {unknown} show macOS the chip's own ID",
            packet.len() - 1
        );
    }
    failed == 0
}

fn half_sent(p: &Model<'_, '_>) -> bool {
    p.open(b"bluetoothd");
    p.write(&[1, 9, 0x10, 0, 1, 1, 0xfc, 6, 1, 2, 3, 4, 5, 6]);
    p.chip.borrow_mut().pause_after = 7;
    p.lock()
        .with_port(|port| port.service(p, p.bluetool(), p.irq(), &mut 0));
    p.chip.borrow_mut().cts = true;
    p.close();
    p.open(b"bluetoothd");
    p.write(RESET);
    p.work();
    let reset = p.chip.borrow().resets == 1 && p.chip.borrow().confused == 0;
    reset && p.read(RX) == RESET_REPLY
}

fn wakes_after_full_ring(p: &Model<'_, '_>) -> bool {
    p.open(b"bluetoothd");
    for _ in 0..40 {
        p.send(&acl(500));
    }
    p.work();
    assert!(!p.chip.borrow().waiting.is_empty() && !p.pending.get());
    p.read(1000);
    p.pending.get()
}

fn recovers(p: &Model<'_, '_>) -> bool {
    p.open(b"bluetoothd");
    p.send(&[2, 0x0b, 0x20, 0xff, 0x03, 1, 2, 3]);
    p.work();
    p.close();
    p.work();
    p.ns.set(p.ns.get() + 1_000_000_000);
    p.open(b"bluetoothd");
    p.write(QUERY);
    p.work();
    p.read(RX) == MAPPED
}

fn bluetool(p: &Model<'_, '_>) -> bool {
    p.open(b"BlueTool");
    p.write(RESET);
    p.write(&[1, 1, 0x10, 0]);
    p.work();
    let own = p.read(RX);
    p.send(RESET_REPLY);
    p.work();
    p.close();
    p.open(b"bluetoothd");
    p.write(QUERY);
    p.work();
    let untouched = p.chip.borrow().resets == 0;
    own.len() == 22 && untouched && p.read(RX) == MAPPED
}

#[test]
fn serial_worker() {
    let ns = Cell::new(1_000_000_000);
    let irq = reopen(&ns, true);
    let polled = reopen(&ns, false);
    let cases = [
        ("reopen in the middle of a packet", irq && polled),
        (
            "close with a command half sent",
            with_port(&ns, true, half_sent),
        ),
        (
            "wakeup after a full ring",
            with_port(&ns, true, wakes_after_full_ring),
        ),
        (
            "recovery from a truncated packet",
            with_port(&ns, true, recovers),
        ),
        ("BlueTool session", with_port(&ns, true, bluetool)),
    ];
    for (name, ok) in cases {
        std::println!("{} {name}", if ok { "PASS" } else { "FAIL" });
    }
    assert!(cases.iter().all(|(_, ok)| *ok));
}
