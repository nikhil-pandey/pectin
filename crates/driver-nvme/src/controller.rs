//! PCIe controller startup and shutdown from drivers/storage/nvme/controller.hpp.
#![forbid(unsafe_code)]

use crate::queue::{Command, Cursor};

const CONFIG: u32 = 0x14;

#[repr(C)]
pub struct Timing {
    pub stride: u32,
    pub timeout_ms: u32,
    pub supports_pages: bool,
}

pub fn timing(low: u32, high: u32) -> Timing {
    let ticks = low >> 24;
    Timing {
        stride: 4 << (high & 15),
        timeout_ms: if ticks == 0 { 5000 } else { ticks * 500 },
        supports_pages: crate::pages::supports_pages(high),
    }
}

pub fn fatal(status: u32) -> bool {
    status & 2 != 0
}

pub fn settled(status: u32, enabled: bool) -> bool {
    // A fatal controller may still be disabled during recovery.
    if enabled {
        status & 3 == 1
    } else {
        status & 1 == 0
    }
}

pub const fn shutdown(config: u32) -> u32 {
    (config & !(3 << 14)) | (1 << 14)
}

pub const fn shut_down(status: u32) -> bool {
    (status >> 2) & 3 == 2
}

pub const fn shutdown_ms(rtd3e_us: u32) -> u32 {
    match rtd3e_us.div_ceil(1000) {
        0..5000 => 5000,
        60001.. => 60000,
        ms => ms,
    }
}

#[repr(C)]
pub struct QueueAddresses {
    pub submission: u64,
    pub completion: u64,
}

impl QueueAddresses {
    fn dma(self) -> Self {
        Self {
            submission: pectin_platform_pcie::dma(self.submission),
            completion: pectin_platform_pcie::dma(self.completion),
        }
    }
}

pub trait Startup {
    fn write(&self, offset: u32, value: u32);
    fn timeout_ms(&self) -> u32;
    fn now_us(&self) -> u64;
    fn status(&self) -> u32;
    fn delay_us(&self, us: u32);
    fn prepare(&self, id: u32, initial: Cursor) -> QueueAddresses;
    fn publish(&self);
    fn submit(&self, command: &mut Command) -> bool;
}

// Match platform::wait_us_until. A ready status wins even at the deadline.
fn wait(io: &impl Startup, timeout_ms: u32, interval_us: u32, ready: impl Fn(u32) -> bool) -> bool {
    let budget = u64::from(timeout_ms) * 1000;
    let began = io.now_us();
    while !ready(io.status()) {
        if io.now_us().wrapping_sub(began) >= budget {
            return false;
        }
        io.delay_us(interval_us);
    }
    true
}

pub fn stop(io: &impl Startup, config: u32, rtd3e_us: u32) -> bool {
    io.write(CONFIG, shutdown(config));
    wait(io, shutdown_ms(rtd3e_us), 1000, shut_down)
}

pub fn start(io: &impl Startup) -> bool {
    const QUEUE_SIZES: u32 = 0x24;
    const SUBMISSIONS: u32 = 0x28;
    const COMPLETIONS: u32 = 0x30;
    const ADMIN_DEPTH: u32 = 32;
    const IO_DEPTH: u32 = 64;
    const ENTRY_SIZES: u32 = (6 << 16) | (4 << 20);

    // INTMS and INTMC must remain untouched with MSI-X enabled.
    io.write(CONFIG, 0);
    if !wait(io, io.timeout_ms(), 100, |status| settled(status, false)) {
        return false;
    }
    let admin = io.prepare(0, Cursor::reset()).dma();
    io.write(QUEUE_SIZES, (ADMIN_DEPTH - 1) * 0x10001);
    io.write(SUBMISSIONS, admin.submission as u32);
    io.write(SUBMISSIONS + 4, (admin.submission >> 32) as u32);
    io.write(COMPLETIONS, admin.completion as u32);
    io.write(COMPLETIONS + 4, (admin.completion >> 32) as u32);
    io.publish();
    io.write(CONFIG, ENTRY_SIZES | 1);
    if !wait(io, io.timeout_ms(), 100, |status| settled(status, true))
        || !io.submit(&mut Command::request_pair())
    {
        return false;
    }

    // Reset the I/O pair only after Set Features has succeeded.
    let data = io.prepare(1, Cursor::reset()).dma();
    io.submit(&mut Command::create(false, IO_DEPTH, data.completion))
        && io.submit(&mut Command::create(true, IO_DEPTH, data.submission))
}

#[repr(C)]
pub struct HostMemory {
    pub physical: u64,
    pub pages: u32,
    pub entries: u32,
}

impl HostMemory {
    pub fn command(&self, returning: bool) -> Command {
        const ENABLE: u32 = 1;
        const RETURN: u32 = 2;
        Command::host_memory(
            if returning { ENABLE | RETURN } else { ENABLE },
            self.pages,
            pectin_platform_pcie::dma(self.physical),
            self.entries,
        )
    }
}

pub enum Recovery {
    Failed,
    Online,
    Returned(bool),
}

// Reset disables the host memory buffer. The new queues go online before
// returning the existing descriptors, just as after the initial startup.
pub fn recover(io: &impl Startup, online: impl FnOnce() -> HostMemory) -> Recovery {
    if !start(io) {
        return Recovery::Failed;
    }
    let memory = online();
    if memory.entries == 0 {
        return Recovery::Online;
    }
    Recovery::Returned(io.submit(&mut memory.command(true)))
}
