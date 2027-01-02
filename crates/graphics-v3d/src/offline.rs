//! Offline V3D address space, submission logs and simulated Pi 5 device identity.

#![forbid(unsafe_code)]

use crate::device::PAGE_SIZE;

pub(crate) const MAX_SUBMITS: usize = 2048;

// The first four fields of mf_offline. A buffer token identifies a caller-owned
// object. The table never reads the object or moves it when compacting the list.
#[repr(C)]
pub(crate) struct Buffers<T> {
    pub next_va: u32,
    pub last_handle: u32,
    pub bos: [T; 1024],
    pub bo_count: u32,
}

impl<T: Copy + Eq> Buffers<T> {
    pub fn allocate<M>(
        &mut self,
        token: T,
        size: u32,
        map: impl FnOnce() -> Option<M>,
    ) -> Option<(u32, u32, M)> {
        let slot = self.bos.get_mut(self.bo_count as usize)?;
        let mapping = map()?;
        let offset = self.next_va;
        // Match the 32-bit V3D address space and leave a guard page after each BO.
        self.next_va = offset.wrapping_add(size).wrapping_add(PAGE_SIZE);
        self.last_handle = self.last_handle.wrapping_add(1);
        *slot = token;
        self.bo_count += 1;
        Some((self.last_handle, offset, mapping))
    }

    pub fn remove(&mut self, token: T) {
        let Some(live) = self.bos.get_mut(..self.bo_count as usize) else {
            return;
        };
        if let Some(&last) = live.last()
            && let Some(slot) = live.iter_mut().find(|entry| **entry == token)
        {
            *slot = last;
            self.bo_count -= 1;
        }
    }
}

pub(crate) fn record<T>(log: &mut [T; MAX_SUBMITS], count: &mut u32, job: T) -> bool {
    let Some(slot) = log.get_mut(*count as usize) else {
        return false;
    };
    *slot = job;
    *count += 1;
    true
}

#[repr(C)]
pub(crate) struct Identity {
    pub core_ident0: u32,
    pub core_ident1: u32,
    pub hub_ident3: u32,
}

#[cfg(any(
    native_failure_test,
    test,
    feature = "diagnostic",
    all(feature = "compiler-test", feature = "hosted"),
    native_byte_dot,
    native_command_list,
    native_prepared_test
))]
impl Identity {
    pub const FIRST_ADDRESS: u32 = 0x0010_0000;

    // V3D 7.1.7, four slices with four QPUs each and 16 KiB of VPM.
    pub const PI5: Self = Self {
        core_ident0: (7 << 24) | 0x443356,
        core_ident1: (2 << 28) | (4 << 8) | (4 << 4) | 1,
        hub_ident3: 7 << 8,
    };
}

impl Identity {
    // enum drm_v3d_param in Mesa 26.3.2 include/drm-uapi/v3d_drm.h.
    pub fn param(&self, param: u32) -> Option<u64> {
        match param {
            3 => Some(self.hub_ident3.into()),
            4 => Some(self.core_ident0.into()),
            5 => Some(self.core_ident1.into()),
            7..=9 => Some(1), // TFU, CSD, cache flush
            _ => None,
        }
    }
}
