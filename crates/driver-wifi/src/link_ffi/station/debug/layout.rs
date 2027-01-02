//! Public debug ioctl layout from drivers/wifi/cyw43455_debug_ioctl.h
//! at a5fffc73. The driver and the host header generator share this file.
#![forbid(unsafe_code)]

use core::ffi::c_char;
use core::mem::offset_of;

pub const VERSION: u32 = 6;
pub const IOCTL_INDEX: u64 = 240;
pub const WIFI_DEBUG_DATA_MAX: usize = 1514;

#[cfg(not(target_os = "none"))]
pub const IFNAME: &str = "wdbg0";

macro_rules! codes {
    ($table:ident, $($name:ident=$number:literal),+ $(,)?) => {
        $(pub const $name:u32=$number;)+
        #[cfg(not(target_os="none"))]
        pub const $table:&[(&str,u32)]= &[$((stringify!($name),$name)),+];
    };
}

codes!(
    OPERATIONS,
    STATUS = 0,
    CONNECT = 1,
    DISCONNECT = 2,
    RX_EAPOL = 3,
    TX_EAPOL = 4,
    SET_CCMP = 5,
    AUTHORIZE = 6,
    RX_SAE = 7,
    TX_SAE = 8,
    FINISH_SAE = 9,
);
codes!(
    STATES,
    IDLE = 0,
    JOINING = 1,
    ASSOCIATED = 2,
    CONNECTED = 3,
    FAILED = 4,
    TRANSPORT_FAILED = 5,
    ROAMING = 6,
);

macro_rules! request {
    (@type $field:ident) => {$field};
    (@type $field:ident [$len:expr]) => {[$field;$len]};
    ($($name:ident:$field:ident $([$len:expr])?),+ $(,)?) => {
        #[repr(C)]
        pub struct Request {
            $(pub $name:request!(@type $field $([$len])?),)+
        }

        #[cfg(not(target_os="none"))]
        pub const FIELDS:&[(&str,&str,&str)]= &[
            $((stringify!($name),stringify!($field),stringify!($([$len])?))),+
        ];
    };
}

request! {
    ifname: c_char[16],
    version: u32,
    operation: u32,
    state: u32,
    token: u32,
    data_bytes: u32,
    wire_rsn_bytes: u16,
    scan_rssi_dbm: i16,
    link_rssi_dbm: i16,
    chanspec: u16,
    mac: u8[6],
    bssid: u8[6],
    ssid_bytes: u8,
    key_index: u8,
    pairwise: u8,
    has_rsc: u8,
    sae: u8,
    sae_h2e: u8,
    auth_event: u8,
    ap_rsnxe_bytes: u8,
    wire_rsnxe_bytes: u8,
    reserved: u8[3],
    rsc: u8[6],
    ssid: u8[32],
    data: u8[WIFI_DEBUG_DATA_MAX],
    association_generation: u32,
}

const _: () = {
    assert!(size_of::<Request>() == 1624 && align_of::<Request>() == 4);
    assert!(offset_of!(Request, version) == 16 && offset_of!(Request, token) == 28);
    assert!(offset_of!(Request, wire_rsn_bytes) == 36 && offset_of!(Request, mac) == 44);
    assert!(offset_of!(Request, ssid_bytes) == 56 && offset_of!(Request, rsc) == 68);
    assert!(offset_of!(Request, ssid) == 74 && offset_of!(Request, data) == 106);
    assert!(offset_of!(Request, association_generation) == 1620);
};
