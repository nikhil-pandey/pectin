//! Station configuration and the 26B131 channel inventory from
//! cyw43455_link.cpp and wifi_native_boot.cpp at 6384fd56.
use super::{Active, Worker};
use crate::apple::{self, Inventory};
use crate::station::{mac_number, unicast_bssid};
use pectin_kernel_iokit::log_words;

// SAFETY: The worker lends an initialized station and two readable
// country bytes, or null. The payload is separate from both.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_set_country(
    worker: Worker,
    country: Option<&[u8; 2]>,
) -> bool {
    let Some(&[a, b]) = country else { return false };
    if !a.is_ascii_uppercase() || !b.is_ascii_uppercase() {
        return false;
    }
    let mut active = Active::new(&worker);
    let mut payload = [a, b, 0, 0, 0, 0, 0, 0, a, b, 0, 0];
    if active.iovar(c"country", &payload) {
        return true;
    }
    payload[4..8].fill(0xff); // Retry the same country with revision -1.
    active.iovar(c"country", &payload)
}

// SAFETY: The worker lends a live station and the six immutable address
// bytes copied from the endpoint under its lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_set_cur_etheraddr(
    worker: Worker,
    mac: Option<&[u8; 6]>,
) -> bool {
    let Some(mac) = mac.filter(|address| unicast_bssid(address)) else {
        return false;
    };
    let ok = Active::new(&worker).iovar(c"cur_etheraddr", mac);
    // SAFETY: A 64-bit peer address and one unsigned boolean.
    unsafe {
        log_words(
            c"[pectin:wifi] cur_etheraddr=%012llx ok=%u\n",
            &[mac_number(mac), ok.into()],
        )
    }
    ok
}

// SAFETY: The station worker holds the radio through both commands.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_set_radio_power(worker: Worker, on: bool) -> bool {
    let mut active = Active::new(&worker);
    // WL_RADIO_SW_DISABLE mask and state. Always issue both commands.
    let radio = (0x0001_0000u32 | u32::from(!on)).to_le_bytes();
    if on {
        let rf = active.set(11, None, &radio);
        let mpc = active.iovar(c"mpc", &[0; 4]);
        rf || mpc
    } else {
        let mpc = active.iovar(c"mpc", &1u32.to_le_bytes());
        let rf = active.set(11, None, &radio);
        mpc || rf
    }
}

// SAFETY: Both callers zero their own complete channel inventory and
// publish it under the endpoint lock only after this function returns.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_channels(worker: Worker, channels: &mut Inventory) {
    let mut active = Active::new(&worker);
    let mut country = [0; 12];
    if active.get(c"country", &mut country)
        && let Some(code) = apple::firmware_country(&country)
    {
        channels.country = code;
    }
    let mut list = [0; 1536]; // BRCMF_DCMD_MEDLEN
    let reply = active
        .query(262, Some(c"chanspecs"), &mut list, true, &[])
        .and_then(|size| list.get(..size))
        .unwrap_or_default();
    if !apple::parse_channels(reply, channels) {
        // SAFETY: The static format has no arguments.
        unsafe {
            log_words(
                c"[pectin:wifi] native firmware channel list unavailable\n",
                &[],
            )
        };
        return;
    }
    let mut kept = 0;
    let mut allowed = 0;
    let mut dfs = 0;
    for index in 0..channels.count as usize {
        let Some(mut channel) = channels.entries.get(index).copied() else {
            break;
        };
        let mut response = [0; 4];
        let selector = u32::from(channel.chanspec).to_le_bytes();
        if active
            .query(262, Some(c"per_chan_info"), &mut response, false, &selector)
            .is_none()
        {
            // SAFETY: The 16-bit channel is promoted to unsigned.
            unsafe {
                log_words(
                    c"[pectin:wifi] native per_chan_info failed chanspec=%04x\n",
                    &[channel.chanspec.into()],
                )
            }
            channels.count = 0;
            return;
        }
        channel.flags = apple::firmware_scan_flags(channel.flags, u32::from_le_bytes(response));
        if channel.flags != 0 {
            let Some(destination) = channels.entries.get_mut(kept) else {
                break;
            };
            *destination = channel;
            kept += 1;
            allowed += u32::from(channel.flags & apple::ACTIVE != 0);
            dfs += u32::from(channel.flags & apple::DFS != 0);
        }
    }
    channels.count = kept as u32;
    // SAFETY: Three unsigned counts followed by a country string. The caller
    // zeroed that field and firmware_country accepts only terminated codes.
    unsafe {
        log_words(
            c"[pectin:wifi] native firmware channels count=%u active=%u dfs=%u country=%s\n",
            &[
                channels.count.into(),
                allowed.into(),
                dfs.into(),
                channels.country.as_ptr() as u64,
            ],
        )
    }
}
