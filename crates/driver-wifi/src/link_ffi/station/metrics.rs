//! Station measurements from cyw43455_link.cpp at 6384fd56.
use super::{Active, Worker};
#[cfg(target_os = "none")]
use core::mem::MaybeUninit;

impl Active<'_> {
    fn signal(&mut self, code: u32, bytes: &mut [u8]) -> Option<i16> {
        self.query(code, None, bytes, true, &[])?;
        let value = i32::from_le_bytes(*bytes.first_chunk()?);
        (-127..0).contains(&value).then_some(value as i16)
    }

    fn associated(&mut self) -> bool {
        matches!(self.events().phase, 2 | 3)
    }

    #[cfg(target_os = "none")]
    pub(super) fn read_bssid(&mut self, current: &mut [u8; 6]) -> bool {
        use crate::station::unicast_bssid;
        self.query(23, None, current, false, &[]).is_some() && unicast_bssid(current)
    }

    pub(super) fn read_rssi(&mut self) -> Option<i16> {
        if !self.associated() {
            return None;
        }
        // WLC_GET_RSSI returns the signal word in a 12-byte SCB record.
        self.signal(127, &mut [0; 12])
    }

    pub(super) fn read_noise(&mut self) -> Option<i16> {
        self.signal(135, &mut [0; 4])
    }

    #[cfg(target_os = "none")]
    pub(super) fn read_rate(&mut self) -> Option<u32> {
        if !self.associated() {
            return None;
        }
        let mut raw = [0; 4];
        self.query(12, None, &mut raw, true, &[])?;
        let half_mbps = u32::from_le_bytes(raw);
        (half_mbps != 0).then_some(half_mbps.wrapping_add(1) / 2)
    }

    #[cfg(target_os = "none")]
    pub(super) fn read_nrate(&mut self) -> Option<u32> {
        if self.events().phase != 3 || self.transport().nrate_refused {
            return None;
        }
        let mut raw = [0; 4];
        if !self.get(c"nrate", &mut raw) {
            let transport = self.transport();
            transport.nrate_refused = transport.firmware_status != 0;
            return None;
        }
        Some(u32::from_le_bytes(raw))
    }

    #[cfg(all(target_os = "none", not(feature = "debug-station")))]
    pub(super) fn confirms_peer(&mut self) -> bool {
        let mut current = [0; 6];
        self.events().phase == 3
            && self.read_bssid(&mut current)
            && current == self.events().association.bssid
    }
}

impl Worker {
    /// # Safety
    /// The station worker lends its live controller exclusively through
    /// any events received during the synchronous query.
    pub(crate) unsafe fn read_rssi(&self) -> Option<i16> {
        Active::new(self).read_rssi()
    }

    /// # Safety
    /// As for read_rssi, including a query before association.
    pub(crate) unsafe fn read_noise(&self) -> Option<i16> {
        Active::new(self).read_noise()
    }
}

// SAFETY: The native station owns the worker and separate writable result.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_read_rssi(
    worker: Worker,
    out: &mut MaybeUninit<i16>,
) -> bool {
    // SAFETY: The exclusive station borrow lasts through the query.
    let Some(value) = (unsafe { worker.read_rssi() }) else {
        return false;
    };
    out.write(value);
    true
}

// SAFETY: The native station owns the worker and separate writable result.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_read_noise(
    worker: Worker,
    out: &mut MaybeUninit<i16>,
) -> bool {
    // SAFETY: The exclusive station borrow lasts through the query.
    let Some(value) = (unsafe { worker.read_noise() }) else {
        return false;
    };
    out.write(value);
    true
}

// SAFETY: The native station lends its controller and an output word.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_read_rate(
    worker: Worker,
    out: &mut MaybeUninit<u32>,
) -> bool {
    let Some(value) = Active::new(&worker).read_rate() else {
        return false;
    };
    out.write(value);
    true
}

// SAFETY: The native station lends its controller and an output word.
// Only the worker updates the refusal flag for this firmware session.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_read_nrate(
    worker: Worker,
    out: &mut MaybeUninit<u32>,
) -> bool {
    let Some(value) = Active::new(&worker).read_nrate() else {
        return false;
    };
    out.write(value);
    true
}

// SAFETY: The station worker provides a separate, writable channel slot.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_read_chanspec(
    worker: Worker,
    out: &mut MaybeUninit<u16>,
) -> bool {
    let mut active = Active::new(&worker);
    let mut raw = [0; 4];
    if active.events().phase != 3 || !active.get(c"chanspec", &mut raw) {
        return false;
    }
    let value = u16::from_le_bytes([raw[0], raw[1]]);
    out.write(value);
    value != 0
}

#[cfg(all(target_os = "none", feature = "debug-station"))]
pub(super) fn log_current_peer(worker: &Worker) {
    use crate::station::mac_number;
    let mut active = Active::new(worker);
    let mut current = [0; 6];
    let mut roam = [0; 4];
    let valid = active.read_bssid(&mut current);
    let setting = if active.get(c"roam_off", &mut roam) {
        i32::from_le_bytes(roam)
    } else {
        -1
    };
    // SAFETY: Two peer addresses, a promoted boolean and a signed word
    // occupy the four variadic stack slots in format order.
    unsafe {
        pectin_kernel_iokit::log_words(
            c"[pectin:wifi] firmware peer current=%012llx valid=%u expected=%012llx roam_off=%d\n",
            &[
                mac_number(&current),
                valid.into(),
                mac_number(&active.events().association.bssid),
                setting as u64,
            ],
        )
    }
}
