//! Command and completion words from drivers/storage/nvme/queue.hpp and
//! completion deadlines from drivers/storage/nvme/nvme_bcm2712.cpp.
#![forbid(unsafe_code)]

#[repr(C, align(64))]
pub struct Command {
    pub word: [u32; 16],
}

impl Command {
    const fn new(opcode: u32, namespace: u32) -> Self {
        let mut word = [0; 16];
        word[0] = opcode;
        word[1] = namespace;
        Self { word }
    }

    fn pair(&mut self, index: usize, value: u64) {
        self.word[index] = value as u32;
        self.word[index + 1] = (value >> 32) as u32;
    }

    pub fn request_pair() -> Self {
        let mut cmd = Self::new(0x09, 0);
        cmd.word[10] = 7;
        cmd
    }

    pub fn create(submission: bool, depth: u32, address: u64) -> Self {
        let mut cmd = Self::new(if submission { 1 } else { 5 }, 0);
        cmd.pair(6, address);
        cmd.word[10] = (depth.wrapping_sub(1) << 16) | 1;
        // SQ 1 uses CQ 1. CQ 1 signals MSI-X vector 0, shared with admin.
        cmd.word[11] = if submission { 0x10001 } else { 3 };
        cmd
    }

    pub fn identify(namespace: bool, address: u64) -> Self {
        let mut cmd = Self::new(6, u32::from(namespace));
        cmd.pair(6, address);
        cmd.word[10] = u32::from(!namespace);
        cmd
    }

    pub fn health(address: u64) -> Self {
        let mut cmd = Self::new(2, u32::MAX);
        cmd.pair(6, address);
        cmd.word[10] = (127 << 16) | 2;
        cmd
    }

    pub fn transfer(write: bool, lba: u64, blocks: u32, first: u64, second: u64) -> Self {
        let mut cmd = Self::new(if write { 1 } else { 2 }, 1);
        cmd.set_pages(first, second);
        cmd.pair(10, lba);
        cmd.word[12] = blocks.wrapping_sub(1);
        cmd
    }

    pub fn set_pages(&mut self, first: u64, second: u64) {
        self.pair(6, first);
        self.pair(8, second);
    }

    pub fn flush() -> Self {
        Self::new(0, 1)
    }

    pub const fn write_cache(enable: bool) -> Self {
        let mut cmd = Self::new(9, 0);
        cmd.word[10] = 6;
        cmd.word[11] = enable as u32;
        cmd
    }

    pub const fn write_cache_state() -> Self {
        let mut cmd = Self::new(10, 0);
        cmd.word[10] = 6;
        cmd
    }

    pub fn deallocate(range: u64, count: u32) -> Self {
        let mut cmd = Self::new(0x09, 1);
        cmd.pair(6, range);
        cmd.word[10] = count.saturating_sub(1);
        cmd.word[11] = 1 << 2;
        cmd
    }

    pub fn host_memory(flags: u32, pages: u32, list: u64, entries: u32) -> Self {
        let mut cmd = Self::new(9, 0);
        cmd.word[10] = 0x0d;
        cmd.word[11] = flags;
        cmd.word[12] = pages;
        cmd.pair(13, list);
        cmd.word[15] = entries;
        cmd
    }

    pub fn tag(&mut self, id: u16) {
        self.word[0] = (u32::from(id) << 16) | (self.word[0] & 0xffff);
    }
}

// Standalone commands selected by the native controller. Only Identify
// and the SMART log need the physical address of the scratch DMA page.
#[repr(u32)]
pub enum AdminRequest {
    Controller,
    FirstNamespace,
    Health,
    EnableCache,
    DisableCache,
    ReadCache,
}

impl AdminRequest {
    pub fn command(self, physical: u64) -> Command {
        use pectin_platform_pcie::dma;
        match self {
            Self::Controller => Command::identify(false, dma(physical)),
            Self::FirstNamespace => Command::identify(true, dma(physical)),
            Self::Health => Command::health(dma(physical)),
            Self::EnableCache => Command::write_cache(true),
            Self::DisableCache => Command::write_cache(false),
            Self::ReadCache => Command::write_cache_state(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
#[repr(u32)]
pub enum Outcome {
    Success,
    DeviceError,
    NoRetry,
    OutOfSync,
    Timeout,
}

pub fn decode_status(status: u16) -> Outcome {
    if status & 0x0ffe == 0 {
        Outcome::Success
    } else if status & 0x8000 != 0 {
        Outcome::NoRetry
    } else {
        Outcome::DeviceError
    }
}

pub fn lost_queue(result: Outcome) -> bool {
    matches!(result, Outcome::OutOfSync | Outcome::Timeout)
}

// The I/O queue uses 02h for Read. Never replay a mutation.
pub fn retry(word: u32, result: Outcome, repeated: bool) -> bool {
    !repeated && word & 0xff == 2 && !matches!(result, Outcome::NoRetry | Outcome::Success)
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Cursor {
    pub tail: u16,
    pub head: u16,
    pub next: u16,
    pub phase: bool,
}

impl Cursor {
    pub fn reset() -> Self {
        Self {
            tail: 0,
            head: 0,
            next: 1,
            phase: true,
        }
    }
}

// Submission and completion use different cursor fields. The native caller
// passes each value independently so Rust never borrows the shared ring.
pub fn issue(id: u16, command: &mut Command) -> u16 {
    command.tag(id);
    id.wrapping_add(1).max(1)
}

pub fn posted(tail: u16, depth: u32) -> u16 {
    let next = u32::from(tail) + 1;
    if next == depth { 0 } else { next as u16 }
}

#[repr(C)]
pub struct Consumed {
    pub head: u16,
    pub wrapped: bool,
    pub outcome: Outcome,
}

pub fn complete(head: u16, depth: u32, status: u16, mismatched: bool) -> Consumed {
    let next = head.wrapping_add(1);
    let wrapped = u32::from(next) == depth;
    Consumed {
        head: if wrapped { 0 } else { next },
        wrapped,
        outcome: if mismatched {
            Outcome::OutOfSync
        } else {
            decode_status(status)
        },
    }
}

pub fn doorbell(id: u16, completion: bool, stride: u32) -> u32 {
    let index = 2 * u32::from(id) + u32::from(completion);
    0x1000u32.wrapping_add(index.wrapping_mul(stride))
}

/// Admin commands and ordinary I/O use absolute kernel time. A completed
/// command wins even when the wakeup coincides with its deadline.
pub trait Clock {
    fn uptime(&self) -> u64;
    fn ticks(&self, ns: u64) -> u64;

    fn deadline(&self, timeout_us: u64) -> u64 {
        let now = self.uptime();
        now.wrapping_add(self.ticks(timeout_us.wrapping_mul(1000)))
    }

    fn wait_until<T>(
        &self,
        deadline: u64,
        mut attempt: impl FnMut(bool) -> Option<T>,
    ) -> Option<T> {
        let mut first = true;
        loop {
            if let Some(completion) = attempt(first) {
                return Some(completion);
            }
            if self.uptime() >= deadline {
                return None;
            }
            first = false;
        }
    }
}

// An admin command has one synchronous owner from issue through completion.
// The interrupt handler wakes that owner and never advances its queue.
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Reply {
    pub value: u32,
    pub id: u16,
    pub status: u16,
    pub present: bool,
}

pub trait AdminPort {
    fn store(&self, slot: u16, next: u16, command: &Command);
    fn submit(&self, offset: u32, tail: u16);
    fn wait(&self, slot: u16, phase: bool) -> Reply;
    fn acknowledge(&self, offset: u32, head: u16, phase: Option<bool>);
    fn failed(&self, lost: bool);
}

pub struct AdminQueue {
    pub depth: u32,
    pub stride: u32,
    pub id: u16,
}

impl AdminQueue {
    pub fn execute(
        &self,
        port: &impl AdminPort,
        cursor: Cursor,
        command: &mut Command,
        output: impl FnOnce(u32),
    ) -> Outcome {
        // Each submission owns its command. Tag it in place to avoid a
        // freestanding 64-byte copy that can pull in memcpy using XNU's x18.
        let next = issue(cursor.next, command);
        port.store(cursor.tail, next, command);
        let tail = posted(cursor.tail, self.depth);
        port.submit(doorbell(self.id, false, self.stride), tail);

        // The completion doorbell releases the slot. Copy the result even
        // on errors, then publish it to the caller only after acknowledgment.
        let reply = port.wait(cursor.head, cursor.phase);
        let result = if reply.present {
            let consumed = complete(
                cursor.head,
                self.depth,
                reply.status,
                reply.id != cursor.next,
            );
            port.acknowledge(
                doorbell(self.id, true, self.stride),
                consumed.head,
                consumed.wrapped.then_some(!cursor.phase),
            );
            output(reply.value);
            consumed.outcome
        } else {
            Outcome::Timeout
        };
        if result != Outcome::Success {
            port.failed(lost_queue(result));
        }
        result
    }
}
