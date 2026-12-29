//! PCIe controller startup and shutdown from drivers/storage/nvme/controller.hpp.
#![forbid(unsafe_code)]

use crate::queue::Command;

#[repr(C)]
pub struct Timing {
    pub stride: u32,
    pub timeout_ms: u32,
}

pub fn timing(low: u32, high: u32) -> Timing {
    let ticks = low >> 24;
    Timing {
        stride: 4 << (high & 15),
        timeout_ms: if ticks == 0 { 5000 } else { ticks * 500 },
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

pub fn shutdown(config: u32) -> u32 {
    (config & !(3 << 14)) | (1 << 14)
}

pub fn shut_down(status: u32) -> bool {
    (status >> 2) & 3 == 2
}

pub fn shutdown_ms(rtd3e_us: u32) -> u32 {
    rtd3e_us.div_ceil(1000).clamp(5000, 60000)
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

pub fn start(
    mut write: impl FnMut(u32, u32),
    mut wait: impl FnMut(bool) -> bool,
    mut prepare: impl FnMut(u32) -> QueueAddresses,
    publish: impl FnOnce(),
    mut submit: impl FnMut(&Command) -> bool,
) -> bool {
    const CONFIG: u32 = 0x14;
    const QUEUE_SIZES: u32 = 0x24;
    const SUBMISSIONS: u32 = 0x28;
    const COMPLETIONS: u32 = 0x30;
    const ADMIN_DEPTH: u32 = 32;
    const IO_DEPTH: u32 = 64;
    const ENTRY_SIZES: u32 = (6 << 16) | (4 << 20);

    // INTMS and INTMC must remain untouched with MSI-X enabled.
    write(CONFIG, 0);
    if !wait(false) {
        return false;
    }
    let admin = prepare(0).dma();
    write(QUEUE_SIZES, (ADMIN_DEPTH - 1) * 0x10001);
    write(SUBMISSIONS, admin.submission as u32);
    write(SUBMISSIONS + 4, (admin.submission >> 32) as u32);
    write(COMPLETIONS, admin.completion as u32);
    write(COMPLETIONS + 4, (admin.completion >> 32) as u32);
    publish();
    write(CONFIG, ENTRY_SIZES | 1);
    if !wait(true) || !submit(&Command::request_pair()) {
        return false;
    }

    // Reset the I/O pair only after Set Features has succeeded.
    let data = prepare(1).dma();
    submit(&Command::create(false, IO_DEPTH, data.completion))
        && submit(&Command::create(true, IO_DEPTH, data.submission))
}
