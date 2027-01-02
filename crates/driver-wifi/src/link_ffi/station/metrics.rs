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

    fn read_bssid(&mut self, current: &mut [u8; 6]) -> bool {
        #[cfg(native_wifi_cpp)]
        use crate::link_host::frames::unicast_bssid;
        #[cfg(not(native_wifi_cpp))]
        use crate::station::unicast_bssid;
        self.query(23, None, current, false, &[]).is_some() && unicast_bssid(current)
    }
}

impl Worker {
    /// # Safety
    /// The station worker lends its live controller exclusively through
    /// any events received during the synchronous query.
    pub(crate) unsafe fn read_rssi(&self) -> Option<i16> {
        let mut active = Active(self);
        if !active.associated() {
            return None;
        }
        // WLC_GET_RSSI returns the signal word in a 12-byte SCB record.
        active.signal(127, &mut [0; 12])
    }

    /// # Safety
    /// As for read_rssi, including a query before association.
    pub(crate) unsafe fn read_noise(&self) -> Option<i16> {
        Active(self).signal(135, &mut [0; 4])
    }
}

// SAFETY: Both roam checks lend the same initialized, disjoint local peer
// buffer. The worker owns the controller through command completion.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_read_bssid(worker: Worker, current: &mut [u8; 6]) -> bool {
    Active(&worker).read_bssid(current)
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
    let mut active = Active(&worker);
    let mut raw = [0; 4];
    if !active.associated() || active.query(12, None, &mut raw, true, &[]).is_none() {
        return false;
    }
    let half_mbps = u32::from_le_bytes(raw);
    if half_mbps == 0 {
        return false;
    }
    out.write(half_mbps.wrapping_add(1) / 2);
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
    let mut active = Active(&worker);
    if active.events().phase != 3 || active.transport().nrate_refused {
        return false;
    }
    let mut raw = [0; 4];
    if !active.get(c"nrate", &mut raw) {
        let transport = active.transport();
        transport.nrate_refused = transport.firmware_status != 0;
        return false;
    }
    out.write(u32::from_le_bytes(raw));
    true
}

// SAFETY: The station worker provides a separate, writable channel slot.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_read_chanspec(
    worker: Worker,
    out: &mut MaybeUninit<u16>,
) -> bool {
    let mut active = Active(&worker);
    let mut raw = [0; 4];
    if active.events().phase != 3 || !active.get(c"chanspec", &mut raw) {
        return false;
    }
    let value = u16::from_le_bytes([raw[0], raw[1]]);
    out.write(value);
    value != 0
}

// SAFETY: The station worker checks its own active association.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_confirms_peer(worker: Worker) -> bool {
    let mut active = Active(&worker);
    let mut current = [0; 6];
    active.events().phase == 3
        && active.read_bssid(&mut current)
        && current == active.events().association.bssid
}

// SAFETY: The diagnostic worker borrows the station through both queries.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_log_current_peer(worker: Worker) {
    use crate::station::mac_number;
    let mut active = Active(&worker);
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
