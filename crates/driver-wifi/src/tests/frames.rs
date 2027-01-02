//! Station and scan cases from tests/wifi/test_wifi_sdio.cpp at 175d7bb3.
use super::{load_le16, load_le32};
use crate::control::{GLOM_LIMIT, Glom, header, pack_header, round_block};
use crate::station::*;
use core::mem::MaybeUninit;

const RSN: [u8; 22] = [
    48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 2, 0, 0,
];

#[test]
fn firmware_roam_bss() {
    let ssid = b"Pi5";
    let peer = [2, 0x7a, 0xa4, 0x93, 0xcd, 0xe2];
    let old_peer = [0, 0x7a, 0xa4, 0x93, 0xcd, 0xe2];
    // WLC_GET_BSS_INFO prefixes the record with the response size.
    let mut response = [0; 4 + 128 + RSN.len()];
    let size = response.len() as u32;
    response[..4].copy_from_slice(&size.to_le_bytes());
    let record = &mut response[4..];
    record[..4].copy_from_slice(&109u32.to_le_bytes());
    record[4..8].copy_from_slice(&(size - 4).to_le_bytes());
    record[8..14].copy_from_slice(&peer);
    record[18] = ssid.len() as u8;
    record[19..22].copy_from_slice(ssid);
    record[72..74].copy_from_slice(&0xe16au16.to_le_bytes());
    record[88] = 104;
    record[116] = 128;
    record[120] = RSN.len() as u8;
    record[128..].copy_from_slice(&RSN);

    assert!(parse_bss(&record[..record.len() - 1], None).is_none());
    let roam = |bytes: &[u8], requested, reported| {
        let bss = parse_bss(bytes, None).unwrap();
        matches_personal_network(&bss, ssid, requested, Some(reported))
    };
    assert!(roam(record, &peer, &peer));
    assert!(!roam(record, &peer, &old_peer));
    assert!(!roam(record, &old_peer, &old_peer));
    record[19] = b'Z';
    assert!(!roam(record, &peer, &peer));
    record[19] = b'P';
    record[128 + 19] = 8; // SAE-only BSS cannot change the negotiated mode.
    assert!(!roam(record, &peer, &peer));
}

#[test]
fn station_frames() {
    let ssid = b"Pi 5";
    let peer = [2, 0, 0, 0, 0, 7];
    let other = [2, 0, 0, 0, 0, 8];
    let multicast = [1, 0, 0, 0, 0, 8];
    let any = [0; 6];
    assert!(matches_bssid(&any, &peer));
    assert!(matches_bssid(&peer, &peer));
    assert!(!matches_bssid(&peer, &other));
    assert!(!matches_bssid(&any, &multicast));
    assert!(!matches_bssid(&any, &any));
    let mut request = MaybeUninit::uninit();
    let join = pack_station_join(&mut request, ssid, &peer, 0x100b, 0);
    assert_eq!(load_le32(join, 0), ssid.len() as u32);
    assert_eq!(&join[4..8], ssid);
    assert_eq!(&join[36..40], &[255, 0, 0, 0]);
    assert_eq!(&join[40..56], &[255; 16]);
    assert_eq!(&join[56..62], &peer);
    assert_eq!(&join[62..64], &[0; 2]);
    assert_eq!(load_le32(join, 64), 1);
    assert_eq!(load_le16(join, 68), 0x100b);
    // 80 MHz, center 106, control channel 104. Also derive the channel from the sideband.
    let join = pack_station_join(&mut request, ssid, &peer, 0xe16a, 104);
    assert_eq!(load_le16(join, 68), 0xd068);
    assert_eq!(station_join_chanspec(0xe16a, 0), 0xd068);
    assert_eq!(station_join_chanspec(0, 0), 0);

    let mut packet = [0; 16 + 14];
    pack_station_data(packet.first_chunk_mut().unwrap(), 30, 255, 0);
    let h = header(&packet, 2048).unwrap();
    assert_eq!((h.size, h.channel, h.offset), (30, 2, 12));
    assert_eq!((packet[4], h.credit, h.flow), (255, 0, 0));
    let data = parse_bdc(&packet[usize::from(h.offset)..]).unwrap();
    assert_eq!(data.interface, 0);
    assert!(core::ptr::eq(data.ethernet, &packet[16..]));
    assert_eq!(packet[13], 0);
    for (category, priority) in [(1, 1), (2, 5), (3, 6)] {
        pack_station_data(packet.first_chunk_mut().unwrap(), 30, 0, category);
        assert_eq!(packet[13], priority);
    }
    let order = [3, 2, 0, 1];
    for stopped in order {
        let mask = [1 << 2, 1, 1 << 5, 1 << 6][usize::from(stopped)];
        for category in order {
            assert_eq!(flow_stopped(mask, category), stopped == category);
        }
    }

    let mut rsn = RSN;
    assert!(rsn_personal(&rsn, false));
    for size in 0..rsn.len() {
        assert!(!rsn_personal(&rsn[..size], false));
    }
    rsn[20] = 0x40; // Protected management frames required.
    assert!(!rsn_personal(&rsn, false));
    rsn[20] = 0x80; // Protected management frames optional.
    assert!(rsn_personal(&rsn, false));
    rsn[19] = 8;
    assert!(!rsn_personal(&rsn, false));
    assert!(rsn_personal(&rsn, true));
    rsn[20] = 0;
    assert!(!rsn_personal(&rsn, true));
    rsn[20] = 0xc0;
    assert!(rsn_personal(&rsn, true));
    rsn[9] = 255; // Invalid pairwise count.
    assert!(!rsn_personal(&rsn, false));

    let mut key = [0; 16];
    key[..3].copy_from_slice(&[1, 2, 3]);
    let rsc = [1, 2, 3, 4, 5, 6];
    let mut wire = MaybeUninit::uninit();
    let data = pack_ccmp_key(&mut wire, Some(&peer), 0, Some(&key), None);
    assert_eq!(load_le32(data, 0), 0);
    assert_eq!(load_le32(data, 4), 16);
    assert_eq!(&data[8..24], &key);
    assert_eq!(load_le32(data, 112), 4);
    assert_eq!(load_le32(data, 116), 0);
    assert_eq!(load_le32(data, 132), 0);
    assert_eq!(&data[156..162], &peer);
    let data = pack_ccmp_key(&mut wire, None, 2, Some(&key), Some(&rsc));
    assert_eq!(load_le32(data, 0), 2);
    assert_eq!(load_le32(data, 116), 2);
    assert_eq!(load_le32(data, 132), 1);
    assert_eq!(load_le32(data, 140), 0x0605_0403);
    assert_eq!(load_le16(data, 144), 0x0201);
    assert_eq!(load_le32(data, 156), 0);
    let data = pack_ccmp_key(&mut wire, None, 2, None, None);
    assert_eq!(load_le32(data, 0), 2);
    assert_eq!(load_le32(data, 4), 0);
    assert_eq!(load_le32(data, 112), 0);

    let mut eapol = [0; 20];
    eapol[12..14].copy_from_slice(&[0x88, 0x8e]);
    eapol[17] = 2;
    assert!(eapol_frame(&eapol));
    assert!(!eapol_frame(&eapol[..19]));

    let mut legacy = [0; 16];
    legacy[..3].copy_from_slice(&[0x41, 0x10, 9]);
    legacy[8] = 1 << 5; // ESCAN_RESULT
    let mut events = [0; 29];
    pack_sae_events(&mut events, &legacy);
    assert_eq!(&events[..4], &[1, 3, 25, 0]);
    assert_eq!(&events[4..20], &legacy);
    assert_eq!(&events[27..], &[0x38, 0]);

    let mut output = MaybeUninit::uninit();
    let auth = pack_sae_result(&mut output, ssid, &peer, None);
    for flags in 0..=2u16 {
        auth[..2].copy_from_slice(&flags.to_le_bytes());
        let request = parse_sae_request(auth, ssid, &peer);
        assert!(matches!(
            (flags, request),
            (0 | 1, SaeRequest::Start) | (2, SaeRequest::Abort)
        ));
    }
    let invalid =
        |bytes: &[u8], addr| matches!(parse_sae_request(bytes, ssid, addr), SaeRequest::Invalid);
    assert!(invalid(&auth[..59], &peer));
    assert!(invalid(auth, &other));
    auth[12] = b'Z';
    assert!(invalid(auth, &peer));
    auth[12] = ssid[0];
    auth[..2].copy_from_slice(&3u16.to_le_bytes());
    assert!(invalid(auth, &peer));
}

#[test]
#[allow(
    unsafe_code,
    reason = "The transmit request uses uninitialized byte slots"
)]
fn bundled_data_and_sae() {
    // Only the first segment includes the outer SDPCM header. Block padding
    // is excluded from the lengths of both nested frames.
    let mut glom = Glom {
        segments: [0; 64],
        count: 0,
        bytes: 0,
    };
    let mut descriptors = [80, 0, 40, 0];
    assert!(glom.parse(&descriptors));
    assert_eq!(
        (glom.count, glom.bytes, round_block(glom.bytes)),
        (2, 120, 512)
    );
    let mut buffer = [0; 512];
    for (offset, size, sequence, channel) in [(0, 116, 5, 3), (12, 64, 5, 2), (80, 36, 6, 1)] {
        pack_header(buffer[offset..].first_chunk_mut().unwrap(), size, sequence);
        buffer[offset + 5] = channel;
    }
    let valid =
        |data: &[u8]| header(data, GLOM_LIMIT).is_some_and(|outer| glom.validate(data, outer));
    assert!(valid(&buffer));
    buffer[87] = 40;
    assert!(!valid(&buffer));
    buffer[87] = 12;
    buffer[5] |= 0x80;
    assert!(!valid(&buffer));
    assert!(!glom.parse(&descriptors[..3]));
    descriptors[0] = 23;
    assert!(!glom.parse(&descriptors));

    let mut rx = [0; 16 + 24 + 6];
    rx[16] = 0xb0;
    rx[40] = 3;
    let body = sae_event_body(&rx).unwrap();
    assert!(core::ptr::eq(body, &rx[40..]));
    assert!(sae_event_body(&rx[..45]).is_none());
    let peer = [2, 0, 0, 0, 0, 0];
    let mut tx = [MaybeUninit::new(0); 38];
    pack_sae_tx(&mut tx, body, &peer, 11, 42);
    // SAFETY: All slots start initialized and only byte writes follow.
    let tx = unsafe { tx.assume_init_ref() };
    assert_eq!(load_le32(tx, 4), 4000);
    assert_eq!(load_le16(tx, 8), 6);
    assert_eq!(load_le16(tx, 10), 0xb0);
    assert_eq!(load_le16(tx, 12), 11);
    assert_eq!(load_le32(tx, 28), 42);
    assert_eq!((tx[14], tx[20], load_le16(tx, 32)), (2, 2, 3));
    let mut id = [0; 16];
    id[..2].copy_from_slice(&[0x32, 0x12]);
    let mut reply = MaybeUninit::uninit();
    let auth = pack_sae_result(&mut reply, b"Pi", &peer, Some(&id));
    assert_eq!((load_le16(auth, 0), auth[2], load_le32(auth, 8)), (4, 2, 2));
    assert_eq!((auth[12], auth[44]), (b'P', 0x32));
    let auth = pack_sae_result(&mut reply, b"Pi", &peer, None);
    assert_eq!((load_le16(auth, 0), auth[44]), (3, 0));

    let mut dhcp = [0; 42];
    dhcp[12] = 8;
    dhcp[14] = 0x45;
    dhcp[17] = 28;
    dhcp[23] = 17;
    dhcp[35] = 68;
    dhcp[37] = 67;
    assert!(dhcp_frame(&dhcp));
    dhcp[20] = 0x20;
    assert!(!dhcp_frame(&dhcp));
}

#[test]
#[allow(
    unsafe_code,
    reason = "The escan encoder accepts uninitialized byte slots"
)]
fn firmware_scan_frames() {
    let mut request = [MaybeUninit::new(0); PASSIVE_BYTES];
    assert_eq!(
        pack_escan(&mut request, false, 0x1234, false, &[], core::iter::empty()),
        Some(72)
    );
    // SAFETY: All bytes were initialized before the encoder wrote its prefix.
    let data = unsafe { request.assume_init_ref() };
    assert_eq!(load_le32(data, 0), 1);
    assert_eq!(load_le16(data, 4), 1);
    assert_eq!(load_le16(data, 6), 0x1234);
    assert_eq!(&data[44..50], &[0xff; 6]);
    assert_eq!(&data[50..52], &[2, 1]);
    assert_eq!(load_le32(data, 52), u32::MAX);
    assert_eq!(load_le32(data, 68), 0);
    assert_eq!(
        pack_escan(&mut request, true, 0x4321, false, &[], core::iter::empty()),
        Some(80)
    );
    // SAFETY: Each slot remains initialized across the second request.
    let data = unsafe { request.assume_init_ref() };
    assert_eq!(load_le32(data, 0), 2);
    assert_eq!(load_le16(data, 6), 0x4321);
    assert_eq!(load_le16(data, 8), 2);
    assert_eq!(load_le16(data, 10), 72);
    assert_eq!(data[54], 2);
    assert_eq!(load_le32(data, 56), 1);
    assert_eq!(load_le32(data, 60), u32::MAX);
    assert_eq!(load_le32(data, 76), 0);

    // A padded BDC header precedes the Ethernet and BCM headers.
    const ETHERNET: usize = 8;
    const MESSAGE: usize = ETHERNET + 24;
    const SCAN: usize = MESSAGE + 48;
    const BSS: usize = SCAN + 12;
    const SIZE: usize = 132;
    let mut packet = [0; BSS + SIZE];
    packet[..4].copy_from_slice(&[0x20, 6, 0, 1]);
    let eth = &mut packet[ETHERNET..];
    eth[12..16].copy_from_slice(&[0x88, 0x6c, 0x80, 1]);
    eth[20..24].copy_from_slice(&[0x10, 0x18, 0, 1]);
    let message = &mut packet[MESSAGE..];
    message[1] = 2;
    message[7] = 69;
    message[11] = 8;
    message[23] = (SIZE + 12) as u8;
    let scan = &mut packet[SCAN..];
    scan[0] = (SIZE + 12) as u8;
    scan[8..10].copy_from_slice(&0x1234u16.to_le_bytes());
    scan[10] = 1;
    let record = &mut packet[BSS..];
    record[0] = 109;
    record[4] = SIZE as u8;
    record[8] = 2;
    record[18] = 3;
    record[19..22].copy_from_slice(b"abc");
    record[52] = 16;
    record[72..74].copy_from_slice(&0x1006u16.to_le_bytes());
    record[78..80].copy_from_slice(&(-65i16).to_le_bytes());
    record[88] = 6;
    record[116] = 128;
    record[120] = 4;
    record[128..].copy_from_slice(&[1, 2, 0x82, 0x84]);

    let bdc = parse_bdc(&packet).unwrap();
    assert_eq!((bdc.priority, bdc.interface), (6, 0));
    let event = parse_firmware_event(bdc.ethernet).unwrap();
    assert_eq!((event.kind, event.status), (69, 8));
    let network = parse_bss(event.payload, Some(0x1234)).unwrap();
    assert_eq!(
        (network.rssi, network.chanspec, network.control_channel),
        (-65, 0x1006, 6)
    );
    assert_eq!(
        (
            network.bssid[0],
            network.ssid.len(),
            network.information_elements.len()
        ),
        (2, 3, 4)
    );
    assert!(parse_bss(event.payload, Some(0x1235)).is_none());
    assert!(parse_bdc(&packet[..21]).is_none());
    assert!(parse_firmware_event(&bdc.ethernet[..bdc.ethernet.len() - 1]).is_none());
    packet[ETHERNET + 20] ^= 1;
    assert!(parse_firmware_event(&packet[ETHERNET..]).is_none());
    packet[ETHERNET + 20] ^= 1;
    packet[BSS + 18] = 33;
    assert!(parse_bss(&packet[SCAN..], Some(0x1234)).is_none());
    packet[BSS + 18] = 3;
    packet[BSS + 129] = 3;
    assert!(parse_bss(&packet[SCAN..], Some(0x1234)).is_none());
    packet[BSS + 129] = 2;
    packet[BSS + 116] = 127;
    assert!(parse_bss(&packet[SCAN..], Some(0x1234)).is_none());
}
