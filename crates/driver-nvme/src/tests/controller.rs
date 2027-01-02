//! Controller and queue cases from tests/drivers/nvme_host_test.cpp at 6c7d2658.
#![forbid(unsafe_code)]

use core::cell::Cell;

use crate::controller::{QueueAddresses, Startup, start, timing};
use crate::ffi::{sample, stored};
use crate::identify::{ControllerInfo, Report, SmartHealth};
use crate::io::Entry;
use crate::polled::{self, Admission, Poller, Request, State};
use crate::queue::{AdminPort, AdminQueue, Clock, Command, Consumed, Cursor, Outcome, Reply};
use crate::request::Mapping;
use crate::smart::{HealthLog, Sample};

struct Device {
    depth: u32,
    cursor: Cell<Cursor>,
    submitted: Cell<u32>,
    acknowledged: Cell<u32>,
    step: Cell<u32>,
    late: Cell<bool>,
    wrong_id: Cell<bool>,
    failed: Cell<bool>,
    entry: Cell<Option<Reply>>,
}

impl AdminPort for Device {
    fn store(&self, slot: u16, next: u16, c: &Command) {
        let submitted = self.submitted.get();
        assert_eq!(self.step.replace(1), 0);
        assert_eq!(u32::from(slot), submitted % self.depth);
        assert_eq!(c.word[0], ((submitted % 65535 + 1) << 16) | 1);
        self.cursor.set(Cursor {
            next,
            ..self.cursor.get()
        });
        self.entry.set(Some(Reply {
            id: (c.word[0] >> 16) as u16 + u16::from(self.wrong_id.get()),
            value: 0x1234_5678,
            status: u16::from((self.acknowledged.get() / self.depth) & 1 == 0)
                | if self.failed.get() { 2 } else { 0 },
            present: true,
        }));
    }

    fn submit(&self, offset: u32, tail: u16) {
        assert_eq!(self.step.replace(2), 1);
        assert_eq!(offset, 0x1000);
        self.submitted.set(self.submitted.get() + 1);
        assert_eq!(u32::from(tail), self.submitted.get() % self.depth);
        self.cursor.set(Cursor {
            tail,
            ..self.cursor.get()
        });
    }

    fn wait(&self, slot: u16, phase: bool) -> Reply {
        assert_eq!(self.step.replace(3), 2);
        assert_eq!(u32::from(slot), self.acknowledged.get() % self.depth);
        let entry = self.entry.get().unwrap();
        assert_eq!(phase, entry.status & 1 != 0);
        Reply {
            present: !self.late.get(),
            ..entry
        }
    }

    fn acknowledge(&self, offset: u32, head: u16, phase: Option<bool>) {
        assert_eq!(self.step.replace(0), 3);
        assert_eq!(offset, 0x1004);
        self.acknowledged.set(self.acknowledged.get() + 1);
        self.entry.set(None); // Immediate controller reuse of the acknowledged slot.
        assert_eq!(u32::from(head), self.acknowledged.get() % self.depth);
        let cursor = self.cursor.get();
        self.cursor.set(Cursor {
            head,
            phase: phase.unwrap_or(cursor.phase),
            ..cursor
        });
    }

    fn failed(&self, _: bool) {}
}

impl Device {
    fn new(depth: u32) -> Self {
        Self {
            depth,
            cursor: Cell::new(Cursor::reset()),
            submitted: Cell::new(0),
            acknowledged: Cell::new(0),
            step: Cell::new(0),
            late: Cell::new(false),
            wrong_id: Cell::new(false),
            failed: Cell::new(false),
            entry: Cell::new(None),
        }
    }
}

// Native callers select an admin operation. Exercise the raw command directly.
pub(super) fn wrap(depth: u32) {
    let device = Device::new(depth);
    let queue = AdminQueue {
        depth,
        id: 0,
        stride: 4,
    };
    let execute = |output: Option<&mut u32>| {
        queue.execute(
            &device,
            device.cursor.get(),
            &mut Command::transfer(true, 5, 1, 0x1000, 0),
            |value| {
                if let Some(word) = output {
                    *word = value;
                }
            },
        )
    };
    let mut result = 0;
    for _ in 0..131072 {
        assert!(execute(Some(&mut result)) == Outcome::Success);
        assert_eq!(result, 0x1234_5678);
    }
    device.failed.set(true);
    assert!(execute(None) == Outcome::DeviceError);
    device.wrong_id.set(true);
    assert!(execute(None) == Outcome::OutOfSync);
    device.late.set(true);
    result = 0;
    let before = device.cursor.get().head;
    assert!(execute(Some(&mut result)) == Outcome::Timeout);
    assert_eq!(result, 0);
    assert_eq!(device.cursor.get().head, before);
    assert_eq!(device.submitted.get(), 131075);
    assert_eq!(device.acknowledged.get(), 131074);
    let cursor = Cursor::reset();
    assert!(cursor.tail == 0 && cursor.head == 0 && cursor.next == 1 && cursor.phase);
}

impl polled::Port for Device {
    fn next(&self) -> u16 {
        self.cursor.get().next
    }

    fn store(&self, next: u16, command: &Command) -> u16 {
        let tail = self.cursor.get().tail;
        AdminPort::store(self, tail, next, command);
        tail
    }

    fn submit(&self, offset: u32, tail: u16) {
        AdminPort::submit(self, offset, tail);
    }

    fn peek(&self) -> Entry {
        let cursor = self.cursor.get();
        if self.late.get() {
            return Entry {
                head: cursor.head,
                id: 0,
                status: 0,
                present: false,
            };
        }
        let reply = self.wait(cursor.head, cursor.phase);
        Entry {
            head: cursor.head,
            id: reply.id,
            status: reply.status,
            present: reply.present,
        }
    }

    fn acknowledge(&self, offset: u32, consumed: Consumed) {
        let phase = consumed.wrapped.then(|| !self.cursor.get().phase);
        AdminPort::acknowledge(self, offset, consumed.head, phase);
    }
}

struct Sector;

impl Mapping for Sector {
    fn segment(&self, _: u64) -> (u64, u64) {
        (0x1000, 512)
    }
    fn sync(&self, _: u64, _: u64) {}
    fn store(&self, _: u32, _: u32, _: u64) {}
    fn first_entry(&self, _: u32) -> u64 {
        0
    }
    fn publish(&self, _: u32) -> u64 {
        0
    }
}

#[test]
fn polled() {
    for depth in [16, 2] {
        let device = Device::new(depth);
        let poller = Poller {
            port: &device,
            mapping: &Sector,
            depth,
            stride: 4,
            id: 0,
            sector: 512,
            limit: 512,
        };
        let mut state = State {
            offset: 0,
            lba: 0,
            remaining: 0,
            done: 0,
            chunk: 0,
            id: 0,
            op: 0,
        };
        let issue = |state: &mut State| {
            let request = Request {
                op: 1,
                offset: 0,
                device_offset: 5 * 512,
                length: 512,
            };
            assert!(matches!(
                polled::admit(state, request, 512, 6, 512),
                Admission::Accepted
            ));
            assert!(poller.post(state));
            state.id
        };
        let reap = |state: &mut State| {
            // The queue can reclaim the entry as soon as we ring its doorbell.
            let observed = device.entry.get().unwrap().id;
            poller.check(state).map(|outcome| (observed, outcome))
        };
        for _ in 0..4 * depth + 3 {
            device.late.set(true);
            let id = issue(&mut state);
            assert!(reap(&mut state).is_none());
            device.late.set(false);
            assert!(reap(&mut state) == Some((id, Outcome::Success)));
        }
        device.failed.set(true);
        let id = issue(&mut state);
        assert!(reap(&mut state) == Some((id, Outcome::DeviceError)));
    }
}

// SMART snapshots and the controller assignments from nvme_host_test.cpp
// at 594a223f. A failed fetch on the second attempt suppresses cached reads.
#[test]
fn smart_sampling() {
    let mut summary = SmartHealth::default();
    let mut log = HealthLog {
        bytes: [0; 512],
        next_us: 0,
        available: false,
    };
    let mut dma = [0; 512];
    let reads = Cell::new(0);
    let read = |now, log: &mut HealthLog, summary: &mut SmartHealth, dma: &[u8; 512]| {
        sample(now, log, summary, || {
            reads.set(reads.get() + 1);
            (reads.get() != 2).then(|| stored(dma))
        })
    };
    dma[0] = 2;
    dma[1] = 42;
    dma[2] = 1;
    dma[47] = 0x80;
    dma[511] = 0xa5;
    assert!(read(0, &mut log, &mut summary, &dma) == Sample::Refreshed);
    assert_eq!((summary.critical_warning, summary.temperature_k), (2, 298));
    assert_eq!(log.bytes, dma);
    dma.fill(0);
    assert!(read(29_999_999, &mut log, &mut summary, &dma) == Sample::Cached);
    assert_eq!(
        (reads.get(), log.bytes[47], log.bytes[511]),
        (1, 0x80, 0xa5)
    );
    assert!(read(30_000_000, &mut log, &mut summary, &dma) == Sample::Unavailable);
    assert!(read(59_999_999, &mut log, &mut summary, &dma) == Sample::Unavailable);
    assert_eq!(reads.get(), 2);
    dma[5] = 13;
    assert!(read(60_000_000, &mut log, &mut summary, &dma) == Sample::Refreshed);
    assert_eq!(
        (reads.get(), summary.pct_used, summary.critical_warning),
        (3, 13, 0)
    );
    assert_eq!(log.bytes, dma);
}

#[test]
fn reports() {
    let mut bytes = [0u8; 4096];
    bytes[4..10].copy_from_slice(b" S1   ");
    bytes[24..64].fill(b'X');
    bytes[25] = 0xff;
    bytes[64] = b'R';
    bytes[77] = 1;
    bytes[273] = 2;
    bytes[276] = 3;
    bytes[520] = 4;
    bytes[525] = 1;
    bytes[333] = 1;
    bytes[336] = 8;
    let mut info = ControllerInfo {
        online: false,
        pcie_gen: 0,
        pcie_width: 0,
        revision_id: 0,
        vendor_id: 0,
        device_id: 0,
        subsys_vendor_id: 0,
        subsys_id: 0,
        link_status: 0,
        nvme_version: 0,
        sector_bytes: 0,
        total_blocks: 0,
        max_transfer_bytes: 0,
        hmpre_pages: 0,
        hmmin_pages: 0,
        hmminds_pages: 0,
        hmmaxd: 0,
        hmb_bytes: 0,
        rtd3e_us: 0,
        supports_trim: false,
        supports_vwc: false,
        model: [0; 41],
        serial: [0; 21],
        firmware: [0; 9],
        smart: SmartHealth::default(),
    };
    let mut snapshot = [0; 4096];
    stored(&bytes).controller(&mut info, &mut snapshot);
    assert_eq!(&info.serial[..4], b" S1\0");
    assert_eq!(&info.firmware[..2], b"R\0");
    assert_eq!(info.model.iter().position(|&ch| ch == 0), Some(40));
    assert_eq!(info.model[1], b' ');
    assert!(info.supports_vwc && info.supports_trim);
    assert_eq!((info.hmpre_pages, info.hmmin_pages), (512, 3));
    assert_eq!((info.hmminds_pages, info.hmmaxd), (256, 8));
    assert_eq!(info.max_transfer_bytes, 8192);
    for mdts in 0..=u8::MAX {
        bytes[77] = mdts;
        stored(&bytes).controller(&mut info, &mut snapshot);
        let bound = if (1..9).contains(&mdts) {
            4096 << mdts
        } else {
            2_097_152
        };
        assert_eq!(info.max_transfer_bytes, bound);
    }
    for minimum in 0..16 {
        assert_eq!(
            timing(0, 0xfff0_ffff | (minimum << 16)).supports_pages,
            minimum == 0
        );
    }

    bytes.fill(0);
    bytes[26] = 0x1f;
    bytes[190] = 12;
    assert_eq!(Report(|i| bytes[i]).first_namespace().sector_bytes, 0);
    assert!(!stored(&bytes).save_namespace(&mut info, &mut snapshot));
    bytes[4] = 7;
    for exponent in 0..=u8::MAX {
        bytes[190] = exponent;
        let ns = Report(|i| bytes[i]).first_namespace();
        let size = if (9..=16).contains(&exponent) {
            1 << exponent
        } else {
            0
        };
        assert_eq!(ns.sector_bytes, size);
        assert_eq!(ns.total_blocks, 7 << 32);
        assert_eq!(
            stored(&bytes).save_namespace(&mut info, &mut snapshot),
            size != 0
        );
        if size != 0 {
            assert_eq!(info.sector_bytes, size);
        }
    }

    assert_eq!(info.total_blocks, 7 << 32);
    bytes[1] = 44;
    bytes[2] = 1;
    bytes[39] = 0x80;
    bytes[40] = 99;
    bytes[48] = 7;
    bytes[112] = 4;
    bytes[128] = 3;
    bytes[160] = 2;
    let mut smart = SmartHealth::default();
    stored(&bytes).health(&mut smart);
    assert!(smart.valid);
    assert_eq!((smart.temperature_k, smart.avail_spare_thresh), (300, 7));
    assert_eq!(
        (smart.data_units_read, smart.data_units_written),
        (1 << 63, 7)
    );
    assert_eq!(
        (smart.power_cycles, smart.power_on_hours, smart.media_errors),
        (4, 3, 2)
    );
}

#[derive(Default)]
struct Registers {
    fail: u32,
    count: Cell<usize>,
    steps: Cell<u32>,
    allocations: Cell<u32>,
    published: Cell<bool>,
    admin: Cell<Option<Cursor>>,
    entry: Cell<Option<Reply>>,
}

impl Registers {
    fn advance(&self) -> bool {
        let step = self.steps.get() + 1;
        self.steps.set(step);
        step != self.fail
    }
}

impl Startup for Registers {
    fn write(&self, offset: u32, value: u32) {
        // MSI-X leaves INTMS (offset 12) untouched.
        let expected = [
            (20, 0),
            (36, 0x1f001f),
            (40, 0x1000),
            (44, 16),
            (48, 0x2000),
            (52, 17),
            (20, 0x460001),
        ];
        let count = self.count.get();
        assert_eq!((offset, value), expected[count]);
        self.count.set(count + 1);
    }
    fn timeout_ms(&self) -> u32 {
        0
    }
    fn now_us(&self) -> u64 {
        0
    }
    fn status(&self) -> u32 {
        let enabled = self.steps.get() == 1;
        assert_eq!(enabled, self.published.get());
        assert_eq!(self.count.get(), if enabled { 7 } else { 1 });
        u32::from(if self.advance() { enabled } else { !enabled })
    }
    fn delay_us(&self, _: u32) {
        panic!("zero-budget status poll must not sleep");
    }
    fn prepare(&self, id: u32, initial: Cursor) -> QueueAddresses {
        assert!(initial.tail == 0 && initial.head == 0 && initial.next == 1 && initial.phase);
        assert_eq!(self.allocations.get(), id);
        self.allocations.set(id + 1);
        assert_eq!(self.steps.get(), if id == 0 { 1 } else { 3 });
        if id == 0 {
            self.admin.set(Some(initial));
            QueueAddresses {
                submission: 0x10_0000_1000,
                completion: 0x11_0000_2000,
            }
        } else {
            QueueAddresses {
                submission: 0x12_0000_3000,
                completion: 0x13_0000_4000,
            }
        }
    }
    fn publish(&self) {
        assert_eq!(
            (self.count.get(), self.steps.get(), self.allocations.get()),
            (6, 1, 1)
        );
        self.published.set(true);
    }
    fn submit(&self, command: &mut Command) -> bool {
        self.check(&command.word);
        let queue = AdminQueue {
            depth: 32,
            id: 0,
            stride: 4,
        };
        queue.execute(self, self.admin.get().unwrap(), command, |_| {}) == Outcome::Success
    }
}

impl Registers {
    fn check(&self, word: &[u32; 16]) {
        assert!(self.published.get() && self.count.get() == 7);
        if self.steps.get() == 2 {
            assert_eq!((word[0], word[10], word[11]), (9, 7, 0));
        } else {
            let submission = self.steps.get() == 4;
            assert_eq!(word[0], if submission { 1 } else { 5 });
            assert_eq!(word[10], 0x3f0001);
            assert_eq!(word[6], if submission { 0x3000 } else { 0x4000 });
            assert_eq!(word[7], if submission { 18 } else { 19 });
        }
    }
}

// Both fixture queues complete synchronously with the original zero deadline.
pub(super) struct FixtureClock;

impl Clock for FixtureClock {
    fn uptime(&self) -> u64 {
        0
    }

    fn ticks(&self, _: u64) -> u64 {
        0
    }
}

// Exercise the startup commands after the admin queue assigns the tag, as
// in the native callback workload at bd8b3bac. The doorbell frees the reply.
impl AdminPort for Registers {
    fn store(&self, _: u16, next: u16, tagged: &Command) {
        self.admin.set(Some(Cursor {
            next,
            ..self.admin.get().unwrap()
        }));
        let mut word = tagged.word;
        let id = (word[0] >> 16) as u16;
        word[0] &= 0xffff;
        self.check(&word);
        self.entry.set(Some(Reply {
            id,
            value: 0,
            status: if self.advance() { 1 } else { 3 },
            present: true,
        }));
    }

    fn submit(&self, _: u32, tail: u16) {
        self.admin.set(Some(Cursor {
            tail,
            ..self.admin.get().unwrap()
        }));
    }

    fn wait(&self, _: u16, _: bool) -> Reply {
        FixtureClock
            .wait_until(FixtureClock.deadline(0), |_| self.entry.get())
            .unwrap_or_default()
    }

    fn acknowledge(&self, offset: u32, head: u16, phase: Option<bool>) {
        let cursor = self.admin.get().unwrap();
        self.admin.set(Some(Cursor {
            head,
            phase: phase.unwrap_or(cursor.phase),
            ..cursor
        }));
        if offset == 0x1004 {
            self.entry.set(None);
        }
    }

    fn failed(&self, _: bool) {}
}

#[test]
fn startup() {
    for fail in 0..=5 {
        let registers = Registers {
            fail,
            ..Registers::default()
        };
        assert_eq!(start(&registers), fail == 0);
        assert_eq!(registers.steps.get(), if fail == 0 { 5 } else { fail });
        let expected = match fail {
            1 => 0,
            2 | 3 => 1,
            _ => 2,
        };
        assert_eq!(registers.allocations.get(), expected);
    }
}
