//! Synchronous borrows for cyw43455_station.hpp and the scan callback.
//! The radio worker owns each received frame through the last scan callback.
//! Returned views point into that same buffer. No pointers are retained here.
#![allow(
    unsafe_code,
    reason = "Wi-Fi C linkage and borrowed frame and command buffers"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::slice;

use crate::station::{self, StationBss};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ByteView {
    pub bytes: *const u8,
    pub count: usize,
}

impl ByteView {
    pub fn new(bytes: *const u8, count: usize) -> Self {
        Self { bytes, count }
    }

    /// # Safety
    /// A non-null pointer must name count initialized bytes in one immutable
    /// allocation for the duration of the borrow of this view.
    pub unsafe fn as_slice(&self) -> Option<&[u8]> {
        if self.count == 0 {
            return Some(&[]);
        }
        if self.bytes.is_null() || self.count > isize::MAX as usize {
            return None;
        }
        // SAFETY: The caller holds the initialized range while the view is borrowed.
        // The length fits isize and the required alignment is one.
        Some(unsafe { slice::from_raw_parts(self.bytes, self.count) })
    }
}

impl From<&[u8]> for ByteView {
    fn from(data: &[u8]) -> Self {
        Self::new(data.as_ptr(), data.len())
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EscanTarget {
    pub active: bool,
    pub channels: *const u16,
    pub channel_count: u32,
    pub ssids: *const ByteView,
    pub ssid_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ScanBss {
    pub bssid: [u8; 6],
    pub chanspec: u16,
    pub control_channel: u8,
    pub rssi: i16,
    pub phy_noise: i8,
    pub snr: i16,
    pub firmware_flags: u8,
    pub beacon_interval: u16,
    pub capability: u16,
    pub ssid: ByteView,
    pub information_elements: ByteView,
}

impl ScanBss {
    /// # Safety
    /// Lend the SSID and information elements immutably in their original
    /// initialized allocations for as long as the returned record is used.
    pub unsafe fn as_bss(&self) -> Option<station::ScanBss<'_>> {
        Some(station::ScanBss {
            bssid: &self.bssid,
            chanspec: self.chanspec,
            control_channel: self.control_channel,
            rssi: self.rssi,
            phy_noise: self.phy_noise,
            snr: self.snr,
            firmware_flags: self.firmware_flags,
            beacon_interval: self.beacon_interval,
            capability: self.capability,
            // SAFETY: The caller keeps the record and both views live and unchanged.
            ssid: unsafe { self.ssid.as_slice() }?,
            // SAFETY: Same borrow as the SSID, possibly in the same allocation.
            information_elements: unsafe { self.information_elements.as_slice() }?,
        })
    }
}

const _: () = {
    assert!(size_of::<ByteView>() == 16 && align_of::<ByteView>() == 8);
    assert!(offset_of!(ByteView, bytes) == 0 && offset_of!(ByteView, count) == 8);
    assert!(size_of::<EscanTarget>() == 40 && align_of::<EscanTarget>() == 8);
    assert!(offset_of!(EscanTarget, active) == 0 && offset_of!(EscanTarget, channels) == 8);
    assert!(offset_of!(EscanTarget, channel_count) == 16 && offset_of!(EscanTarget, ssids) == 24);
    assert!(offset_of!(EscanTarget, ssid_count) == 32);
    assert!(size_of::<ScanBss>() == 56 && align_of::<ScanBss>() == 8);
    assert!(offset_of!(ScanBss, bssid) == 0 && offset_of!(ScanBss, chanspec) == 6);
    assert!(offset_of!(ScanBss, control_channel) == 8 && offset_of!(ScanBss, rssi) == 10);
    assert!(offset_of!(ScanBss, phy_noise) == 12 && offset_of!(ScanBss, snr) == 14);
    assert!(
        offset_of!(ScanBss, firmware_flags) == 16 && offset_of!(ScanBss, beacon_interval) == 18
    );
    assert!(offset_of!(ScanBss, capability) == 20 && offset_of!(ScanBss, ssid) == 24);
    assert!(offset_of!(ScanBss, information_elements) == 40);
    assert!(size_of::<StationBss>() == 290 && align_of::<StationBss>() == 2);
    assert!(offset_of!(StationBss, bssid) == 0 && offset_of!(StationBss, chanspec) == 6);
    assert!(offset_of!(StationBss, rssi) == 8 && offset_of!(StationBss, rsn_bytes) == 10);
    assert!(offset_of!(StationBss, channel) == 12 && offset_of!(StationBss, sae_h2e) == 13);
    assert!(offset_of!(StationBss, rsnxe_bytes) == 14 && offset_of!(StationBss, rsnxe) == 15);
    assert!(offset_of!(StationBss, rsn) == 32);
};

#[cfg(any(target_os = "none", native_wifi_link))]
impl ScanBss {
    // Write the result in place. Returning the record by value can emit
    // a freestanding memcpy that clobbers the kernel's reserved x18.
    #[inline(always)]
    pub(crate) fn write<'a>(out: &'a mut MaybeUninit<Self>, bss: station::ScanBss<'_>) -> &'a Self {
        let result = out.write(Self {
            bssid: [0; 6],
            chanspec: bss.chanspec,
            control_channel: bss.control_channel,
            rssi: bss.rssi,
            phy_noise: bss.phy_noise,
            snr: bss.snr,
            firmware_flags: bss.firmware_flags,
            beacon_interval: bss.beacon_interval,
            capability: bss.capability,
            ssid: bss.ssid.into(),
            information_elements: bss.information_elements.into(),
        });
        station::write_field(&mut result.bssid, bss.bssid);
        result
    }
}

/// # Safety
/// Lend PASSIVE_BYTES output slots without a target, or TARGETED_BYTES otherwise.
/// For counts within the protocol limits, non-null arrays and names must be
/// readable through the call and disjoint from the output.
#[cfg(any(test, target_os = "none", native_wifi_link))]
pub(super) unsafe fn pack_escan(
    request: *mut MaybeUninit<u8>,
    version2: bool,
    sync_id: u16,
    target: Option<&EscanTarget>,
) -> u32 {
    #[cfg(native_wifi_reference)]
    use crate::link_host::reference::scan::pack_escan as pack;
    #[cfg(not(native_wifi_reference))]
    use crate::station::pack_escan as pack;
    let Some(target) = target else {
        // SAFETY: passive_escan always passes the whole v2-sized array.
        let out = unsafe { slice::from_raw_parts_mut(request, station::PASSIVE_BYTES) };
        // The v1 form also clears the unused end of this fixed-size buffer.
        out.fill(MaybeUninit::new(0));
        return pack(out, version2, sync_id, false, &[], core::iter::empty()).unwrap_or(0);
    };
    let channels = target.channel_count as usize;
    let names = target.ssid_count as usize;
    if channels > station::MAX_CHANNELS
        || names > station::MAX_SSIDS
        || (channels != 0 && (target.channels.is_null() || !target.channels.is_aligned()))
        || (names != 0 && (target.ssids.is_null() || !target.ssids.is_aligned()))
    {
        return 0;
    }
    let channels = if channels == 0 {
        &[]
    } else {
        // SAFETY: The caller lends the checked, aligned prefix of its channel list.
        unsafe { slice::from_raw_parts(target.channels, channels) }
    };
    let names = if names == 0 {
        &[]
    } else {
        // SAFETY: Only these initialized entries of the SSID array are borrowed.
        unsafe { slice::from_raw_parts(target.ssids, names) }
    };
    let ssids = names.iter().map(|name| {
        if name.count > 32 {
            return None;
        }
        // SAFETY: The SSID storage belongs to the live scan request.
        unsafe { name.as_slice() }
    });
    // SAFETY: targeted_escan supplies a separate full-size local command.
    let out = unsafe { slice::from_raw_parts_mut(request, station::TARGETED_BYTES) };
    pack(out, version2, sync_id, target.active, channels, ssids).unwrap_or(0)
}

/// # Safety
/// Lend one readable six-byte address.
// SAFETY: The native worker retains the requested station address.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_unicast_bssid(address: &[u8; 6]) -> bool {
    station::unicast_bssid(address)
}

/// # Safety
/// Lend one readable six-byte address.
// SAFETY: The worker passes its own address or the six-byte firmware peer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_mac_number(mac: &[u8; 6]) -> u64 {
    station::mac_number(mac)
}

/// # Safety
/// Lend an initialized packet immutably for this call.
// SAFETY: The worker retains the frame while deciding whether to deliver it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_eapol_frame(frame: ByteView) -> bool {
    // SAFETY: The packet stays live through classification.
    unsafe { frame.as_slice() }.is_some_and(station::eapol_frame)
}

/// # Safety
/// Supply a readable list and three separate, exclusively writable code bytes.
// SAFETY: router_country passes its own char[3] and the beacon information.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_router_country(
    ies: ByteView,
    code: &mut MaybeUninit<[u8; 3]>,
) -> bool {
    // SAFETY: The caller holds the beacon through extraction.
    let Some(country) = (unsafe { ies.as_slice() }).and_then(station::router_country) else {
        return false;
    };
    code.write(country);
    true
}

/// # Safety
/// Supply an initialized, immutable packet for this call.
// SAFETY: Debug input and output retain the packet during classification.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_dhcp_frame(frame: ByteView) -> bool {
    // SAFETY: The caller lends the live Ethernet packet.
    unsafe { frame.as_slice() }.is_some_and(station::dhcp_frame)
}
