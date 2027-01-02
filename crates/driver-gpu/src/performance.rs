//! IOAccelerator utilization derived from the three V3D busy counters.
#![forbid(unsafe_code)]

use core::ffi::c_void;

// v3d_service.cpp owns the table, service lifetimes and the client lock.
// The first vacant slot wins. A full table silently leaves the client untracked.
#[repr(C)]
#[derive(Default)]
pub struct ClientUsage {
    pub service: *mut c_void,
    pub owner: usize,
    pub gpu_ns: u64,
    pub last_ns: u64,
    pub dirty: bool,
}

pub type Clients = [ClientUsage; 64];

pub fn register(clients: &mut Clients, service: *mut c_void) {
    if let Some(slot) = clients.iter_mut().find(|slot| slot.owner == 0) {
        *slot = ClientUsage {
            service,
            owner: service.addr(),
            dirty: true,
            ..ClientUsage::default()
        };
    }
}

pub fn remove(clients: &mut Clients, owner: usize) {
    if let Some(slot) = clients.iter_mut().find(|slot| slot.owner == owner) {
        *slot = ClientUsage::default();
    }
}

pub fn account(clients: &mut Clients, owner: usize, busy_us: u64, now_us: u64) {
    if let Some(slot) = clients.iter_mut().find(|slot| slot.owner == owner) {
        slot.gpu_ns = slot.gpu_ns.wrapping_add(busy_us.wrapping_mul(1000));
        slot.last_ns = now_us.wrapping_mul(1000);
        slot.dirty = true;
    }
}

// Retain each live service and capture its counters before consuming the
// update. The caller publishes these snapshots after dropping the lock.
pub fn collect(clients: &mut Clients, mut capture: impl FnMut(&ClientUsage)) {
    for slot in clients {
        if slot.owner != 0 && slot.dirty {
            capture(slot);
            slot.dirty = false;
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct BusyTime {
    pub cl_us: u64,
    pub csd_us: u64,
    pub tfu_us: u64,
}

#[repr(C)]
pub struct Utilization {
    pub device: u8,
    pub renderer: u8,
    pub tiler: u8,
}

impl BusyTime {
    pub fn utilization(self, previous: Self, elapsed_us: u64) -> Utilization {
        // A counter that moved backwards contributes nothing to this interval.
        let cl = self.cl_us.saturating_sub(previous.cl_us);
        let csd = self.csd_us.saturating_sub(previous.csd_us);
        let tfu = self.tfu_us.saturating_sub(previous.tfu_us);
        let percent = |busy: u64| {
            if elapsed_us == 0 {
                return 0; // Registration establishes the baseline.
            }
            (busy.wrapping_mul(100) / elapsed_us).min(100) as u8
        };

        // Control lists combine binning and rendering. Both estimates include
        // this time, but it contributes only once to the device total.
        Utilization {
            device: percent(cl.wrapping_add(csd).wrapping_add(tfu)),
            renderer: percent(cl.wrapping_add(csd)),
            tiler: percent(cl.wrapping_add(tfu)),
        }
    }
}
