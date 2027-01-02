//! 26B131 WCL channel, request and event cases from test_wifi_native_wcl.cpp at 873a302e.
use super::{load_le16, load_le32};
use crate::apple::*;
use crate::reports;
use crate::station::{self, router_country};
use crate::station_ffi::{ByteView, EscanTarget, pack_escan};
use core::mem::MaybeUninit;
use std::vec::Vec;

const BSSID: [u8; 6] = [2, 0x7a, 0xa4, 0x93, 0xcd, 0xe0];
const SSID: &[u8; 3] = b"Pi5";
const GHZ2: u32 = 0x08;
const GHZ5: u32 = 0x10;
const ACTIVE: u16 = 0x80;
const DFS: u16 = 0x100;

fn inventory() -> Inventory {
    Inventory {
        count: 0,
        country: [0; 4],
        entries: [const {
            FirmwareChannel {
                chanspec: 0,
                flags: 0,
                widths: 0,
            }
        }; FIRMWARE_CHANNELS],
    }
}

fn store(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

#[test]
#[allow(
    unsafe_code,
    reason = "Apple80211 fills only the available channel records"
)]
fn firmware_channel_inventory() {
    let mut channels = inventory();
    let mut raw = [0; 4 + 8 * 4];
    store(&mut raw, 0, 9);
    assert!(!parse_channels(&raw, &mut channels));
    assert_eq!(channels.count, 0);
    store(&mut raw, 0, 8);
    let advertised = [
        0x100b,
        0xd068,
        0xe16a,
        0xd068,
        0x9005,
        0xc034,
        u32::MAX,
        0x100e,
    ];
    for (index, value) in advertised.into_iter().enumerate() {
        store(&mut raw, 4 + 4 * index, value);
    }
    assert!(parse_channels(&raw, &mut channels));
    assert_eq!(channels.count, 3);
    for (entry, expected) in
        channels
            .entries
            .iter()
            .zip([(0x100b, 0), (0xd068, 0x400), (0x100e, 0)])
    {
        assert_eq!((entry.chanspec, entry.widths), expected);
    }
    assert_eq!(primary_scan_chanspec(104, GHZ5), 0xd068);
    assert_eq!(primary_scan_chanspec(11, GHZ2), 0x100b);
    assert_eq!(primary_scan_chanspec(104, GHZ2), 0);
    assert_eq!(primary_scan_chanspec(11, 0), 0);
    assert_eq!(primary_scan_chanspec(11, GHZ2 | GHZ5), 0);
    for (entry, extra) in channels.entries.iter_mut().zip([0, 8, 0x20]) {
        entry.flags = firmware_scan_flags(entry.flags, 3 | extra);
    }
    assert_ne!(channels.entries[0].flags & ACTIVE, 0);
    assert_ne!(channels.entries[1].flags & DFS, 0);
    assert_eq!(channels.entries[1].flags & ACTIVE, 0);
    assert_eq!(channels.entries[2].flags & ACTIVE, 0);
    assert_eq!(firmware_scan_flags(2, 1), 0);

    let mut storage = [MaybeUninit::new(0); SUPPORTED_BYTES + 1];
    storage[SUPPORTED_BYTES].write(0x5a);
    assert_eq!(
        supported_channels(&channels, 0, 0, storage.first_chunk_mut().unwrap()),
        4
    );
    // SAFETY: Every byte starts initialized, including the trailing sentinel.
    let reply = unsafe { storage.assume_init_ref() };
    for (offset, value) in [
        (0, 1),
        (4, 4),
        (8, 1),
        (12, 11),
        (24, 104),
        (28, 0x112),
        (36, 104),
        (40, 0x510),
    ] {
        assert_eq!(load_le32(reply, offset), value);
    }
    assert_eq!(reply[SUPPORTED_BYTES], 0x5a);
    assert_eq!(
        supported_channels(&channels, GHZ5, 0, storage.first_chunk_mut().unwrap()),
        2
    );
    // SAFETY: Only initialized bytes have been written to the reply.
    let reply = unsafe { storage.assume_init_ref() };
    assert_eq!(load_le32(reply, 12), 104);
    assert_eq!(
        supported_channels(
            &channels,
            GHZ5,
            DFS.into(),
            storage.first_chunk_mut().unwrap()
        ),
        0
    );
    // SAFETY: The empty reply still writes the count to the initialized prefix.
    let reply = unsafe { storage.assume_init_ref() };
    assert_eq!(load_le32(reply, 4), 0);

    channels.country = firmware_country(b"X2\0\0").unwrap();
    assert!(country_matches(&channels.country, None));
    assert!(country_matches(&channels.country, Some(b"X2\0")));
    assert!(!country_matches(&channels.country, Some(b"D2\0")));
}

#[test]
fn rate_details() {
    let vht = reports::decode(0x0283_0015);
    assert_eq!(
        (vht.kind, vht.mcs, vht.streams, vht.width_mhz, vht.guard_ns),
        (2, 5, 1, 80, 400)
    );
    let mut wide = MaybeUninit::new([0; 20]);
    let data = reports::vht_mcs(&mut wide, &vht);
    for (offset, value) in [(0, 1), (4, 5), (8, 1), (12, 80), (16, 400)] {
        assert_eq!(load_le32(data, offset), value);
    }
    let ht = reports::decode(0x0101_0007);
    assert_eq!(
        (ht.kind, ht.mcs, ht.streams, ht.width_mhz, ht.guard_ns),
        (1, 7, 1, 20, 800)
    );
    assert_eq!(reports::decode(0x0101_000f).streams, 2);
    let mut narrow = MaybeUninit::new([0; 8]);
    let data = reports::mcs(&mut narrow, &ht);
    assert_eq!((load_le32(data, 0), load_le32(data, 4)), (1, 7));
    let data = reports::vht_mcs(&mut wide, &ht);
    assert_eq!((load_le32(data, 0), load_le32(data, 8)), (0, 0));
    let legacy = reports::decode(0x0001_006c);
    assert_eq!((legacy.kind, legacy.streams), (0, 0));
    let data = reports::mcs(&mut narrow, &legacy);
    assert_eq!((load_le32(data, 0), load_le32(data, 4)), (0, 0));
}

#[test]
fn scan_requests() {
    let mut wire = [0; SCAN_BYTES];
    wire[4] = 1;
    wire[0x14..0x1a].copy_from_slice(&BSSID);
    for (offset, value) in [
        (0x40, 2),
        (0x54, 2),
        (0x58, 1),
        (0x5c, 11),
        (0x60, 0x0a),
        (0x64, 1),
        (0x68, 104),
        (0x6c, 0x112),
        (0x1318, 2),
        (0x1320, 3),
    ] {
        store(&mut wire, offset, value);
    }
    wire[0x1324..0x1327].copy_from_slice(SSID);
    assert!(scan_request(&wire[..SCAN_BYTES - 1]).is_none());
    let request = scan_request(&wire).unwrap();
    assert!(request.private_address);
    assert_eq!(request.scan_type, 2);
    assert_eq!(request.bssid, &BSSID);
    assert_eq!((request.channel_count, request.ssid_count), (2, 2));
    let ch = channel_at(request.channels, 0).unwrap();
    assert_eq!((ch.version, ch.number, ch.flags), (1, 11, 0x0a));
    let ch = channel_at(request.channels, 1).unwrap();
    assert_eq!((ch.number, ch.flags), (104, 0x112));
    assert!(channel_at(request.channels, 2).is_none());
    assert_eq!(ssid_at(request.ssids, 0).unwrap(), SSID);
    assert!(ssid_at(request.ssids, 1).unwrap().is_empty());
    assert!(ssid_at(request.ssids, 2).is_none());
    store(&mut wire, 0x1320, 33);
    assert!(scan_request(&wire).is_none());
    store(&mut wire, 0x1320, 3);
    store(&mut wire, 0x1318, 11);
    assert!(scan_request(&wire).is_none());
    store(&mut wire, 0x1318, 2);
    store(&mut wire, 0x54, 401);
    assert!(scan_request(&wire).is_none());
}

#[test]
#[allow(
    unsafe_code,
    reason = "Scan selection writes a counted prefix of the channel array"
)]
fn named_scan() {
    let mut allowed = inventory();
    allowed.count = 3;
    for (entry, (number, band, flag)) in
        allowed
            .entries
            .iter_mut()
            .zip([(11, GHZ2, ACTIVE), (36, GHZ5, ACTIVE), (100, GHZ5, DFS)])
    {
        entry.chanspec = primary_scan_chanspec(number, band);
        entry.flags = band as u16 | flag;
    }
    let build = |wire: &[u8]| {
        let request = scan_request(wire).unwrap();
        let mut channels = [MaybeUninit::new(0); FIRMWARE_CHANNELS];
        let plan = scan_target(
            request.scan_type,
            !request.name.is_empty(),
            request.channel_count,
            request.ssid_count,
            request.channels,
            &allowed,
            &mut channels,
        )
        .unwrap();
        let mut names = Vec::new();
        assert!(plan.names(
            request.name,
            request.ssids,
            request.ssid_count,
            |index, name| {
                assert_eq!(index, names.len());
                names.push(name.to_vec());
            }
        ));
        // SAFETY: Every slot starts initialized and scan_target writes channel numbers.
        let first = unsafe { channels[0].assume_init() };
        (plan.active, plan.channel_count, first, names)
    };
    let mut wire = [0; SCAN_BYTES];
    wire[4] = 1;
    store(&mut wire, 0x40, 1);
    let (active, count, _, names) = build(&wire);
    assert!(!active && names.is_empty());
    assert_eq!(count, 3);

    // A single name directs probes without adding a filter to results.
    store(&mut wire, 0x1c, 3);
    wire[0x20..0x23].copy_from_slice(SSID);
    let (active, count, _, names) = build(&wire);
    assert!(active);
    assert_eq!(count, 3);
    assert_eq!(names, [SSID.to_vec()]);
    assert_eq!(scan_request(&wire).unwrap().ssid_count, 0);
    store(&mut wire, 0x54, 1);
    store(&mut wire, 0x5c, 100);
    store(&mut wire, 0x60, GHZ5 | 2);
    let (active, count, first, _) = build(&wire);
    assert!(active);
    assert_eq!((count, first), (1, allowed.entries[2].chanspec));
    store(&mut wire, 0x54, 0);
    store(&mut wire, 0x40, 2);
    let (active, _, _, names) = build(&wire);
    assert!(!active && names.is_empty());
    store(&mut wire, 0x40, 1);
    store(&mut wire, 0x1318, 1);
    store(&mut wire, 0x1320, 2);
    let (active, _, _, names) = build(&wire);
    assert!(active);
    assert_eq!((names.len(), names[0].len()), (1, 2));

    // A reconnect list can include an empty wildcard.
    store(&mut wire, 0x1318, 3);
    store(&mut wire, 0x1320 + 56, 3);
    wire[0x1324 + 56..0x1327 + 56].copy_from_slice(SSID);
    let (active, count, _, names) = build(&wire);
    assert!(active && names[2].is_empty());
    assert_eq!((names.len(), count), (3, 3));
    assert_eq!(names[1], SSID);
    store(&mut wire, 0x40, 2);
    let (active, _, _, names) = build(&wire);
    assert!(!active && names.len() == 3);
    store(&mut wire, 0x40, 1);
    store(&mut wire, 0x1318, 0);
    store(&mut wire, 0x1c, 32);
    let (active, _, _, names) = build(&wire);
    assert!(active && names[0].len() == 32);
    store(&mut wire, 0x1c, 33);
    assert!(scan_request(&wire).is_none());
}

#[test]
fn router_country_codes() {
    let ies = b"\x00\x01n\x07\x06DE \x01\x0d\x14";
    assert_eq!(router_country(ies), Some(*b"DE\0"));
    for bad in [
        &ies[..3],
        &ies[..ies.len() - 1],
        &[],
        b"\x07\x03XX ",
        b"\x07\x03de ",
    ] {
        assert!(router_country(bad).is_none());
    }
    assert_eq!(router_country(b"\x07\x03XK ").unwrap()[1], b'K');
}

#[test]
#[allow(
    unsafe_code,
    reason = "The existing cases exercise counted native arrays including missing pointers"
)]
fn targeted_firmware_scan() {
    let channels = [0x100b, 0xd068, 0xd02c];
    let names = [
        ByteView::from(SSID.as_slice()),
        ByteView::new(core::ptr::null(), 0),
    ];
    let target = EscanTarget {
        active: true,
        channels: channels.as_ptr(),
        channel_count: 3,
        ssids: names.as_ptr(),
        ssid_count: 2,
    };
    let empty = EscanTarget {
        active: false,
        channels: core::ptr::null(),
        channel_count: 0,
        ssids: core::ptr::null(),
        ssid_count: 0,
    };
    let mut buffer = [MaybeUninit::new(0); station::TARGETED_BYTES];
    for v2 in [false, true] {
        let fixed = if v2 { 80usize } else { 72 };
        // SAFETY: Both counted arrays are fully initialized and outlive this call.
        let bytes = unsafe { pack_escan(buffer.as_mut_ptr(), v2, 0x1234, Some(&target)) };
        assert_eq!(bytes as usize, fixed + 8 + 2 * 36);
        // SAFETY: All slots start initialized and the encoder only writes bytes.
        let data = unsafe { buffer.assume_init_ref() };
        assert_eq!(load_le16(data, 6), 0x1234);
        assert_eq!(data[if v2 { 56 } else { 51 }], 0);
        assert_eq!(load_le32(data, fixed as u32 - 4), 0x20003);
        for (index, expected) in [0x100b, 0xd068, 0xd02c, 0].into_iter().enumerate() {
            assert_eq!(load_le16(data, fixed + 2 * index), expected);
        }
        assert_eq!(load_le32(data, fixed as u32 + 8), 3);
        assert_eq!(&data[fixed + 12..fixed + 15], SSID);
        assert_eq!(load_le32(data, fixed as u32 + 8 + 36), 0);
        if v2 {
            assert_eq!(u32::from(load_le16(data, 10)), bytes - 8);
        }
        let wildcard = EscanTarget {
            active: true,
            ..empty
        };
        // SAFETY: Both counts are zero and the entire output is writable.
        let size = unsafe { pack_escan(buffer.as_mut_ptr(), v2, 1, Some(&wildcard)) };
        assert_eq!(size as usize, fixed + 36);
        // SAFETY: The rewritten command remains initialized.
        let data = unsafe { buffer.assume_init_ref() };
        assert_eq!(load_le32(data, fixed as u32 - 4), 0x10000);
        assert_eq!(load_le32(data, fixed as u32), 0);
        let mut baseline = [MaybeUninit::new(0); station::PASSIVE_BYTES];
        // SAFETY: Each variant has its own full-sized initialized output.
        unsafe {
            assert_eq!(
                pack_escan(buffer.as_mut_ptr(), v2, 1, Some(&empty)),
                pack_escan(baseline.as_mut_ptr(), v2, 1, None)
            );
            assert_eq!(
                &buffer.assume_init_ref()[..fixed],
                &baseline.assume_init_ref()[..fixed]
            );
        }
    }
    let missing = EscanTarget {
        active: true,
        channel_count: 1,
        ..empty
    };
    let excessive = EscanTarget {
        ssid_count: station::MAX_SSIDS as u32 + 1,
        ..target
    };
    for invalid in [missing, excessive] {
        // SAFETY: The adapter rejects null or excessive counts before borrowing any array.
        let size = unsafe { pack_escan(buffer.as_mut_ptr(), false, 1, Some(&invalid)) };
        assert_eq!(size, 0);
    }
}

#[test]
fn join_requests() {
    let mut wire = [0; JOIN_BYTES];
    store(&mut wire, 0x14, 8);
    store(&mut wire, 0x1c, 3);
    wire[0x20..0x23].copy_from_slice(SSID);
    let ies = [48, 2, 1, 0, 244, 1, 0x20];
    wire[0xd4] = ies.len() as u8;
    wire[0xd6..0xd6 + ies.len()].copy_from_slice(&ies);
    store(&mut wire, 0x214, 2);
    wire[0x21c..0x222].copy_from_slice(&BSSID);
    wire[0x228..0x22a].copy_from_slice(&0xe16au16.to_le_bytes());
    wire[0x21c + 18..0x222 + 18].copy_from_slice(&BSSID);
    wire[0x21c + 18] = 0;
    wire[0x228 + 18..0x22a + 18].copy_from_slice(&0x100bu16.to_le_bytes());
    let invalid = |wire: &[u8]| matches!(join_request(wire), Err(JoinResult::Invalid));
    assert!(invalid(&wire[..JOIN_BYTES - 1]));
    let request = join_request(&wire).ok().unwrap();
    assert!(matches!(request.authentication, Authentication::Wpa2Psk));
    assert_eq!(request.ssid, SSID);
    assert_eq!(request.association_ies, ies);
    let candidate = candidate_at(request.candidates, 0).unwrap();
    assert_eq!((candidate.bssid, candidate.chanspec), (BSSID, 0xe16a));
    let candidate = candidate_at(request.candidates, 1).unwrap();
    assert_eq!((candidate.bssid[0], candidate.chanspec), (0, 0x100b));
    assert!(candidate_at(request.candidates, 2).is_none());
    let rank = |address: &[u8; 6], channel| {
        candidate_rank(
            request.candidates,
            request.candidate_count,
            address,
            channel,
        )
    };
    let mut scanned = BSSID;
    assert_eq!(rank(&scanned, 0xd068), 0);
    scanned[0] = 0;
    assert_eq!(rank(&scanned, 0x100b), 1);
    scanned[0] = 2;
    // A known BSSID on a changed channel ranks below exact matches.
    assert_eq!(rank(&scanned, 0x100b), 16);
    scanned[0] = 4;
    assert_eq!(rank(&scanned, 0x100b), u32::MAX);
    for length in [319u16, ies.len() as u16 - 1] {
        wire[0xd4..0xd6].copy_from_slice(&length.to_le_bytes());
        assert!(invalid(&wire));
    }
    wire[0xd4..0xd6].copy_from_slice(&(ies.len() as u16).to_le_bytes());
    store(&mut wire, 0x14, 0x1000);
    assert!(matches!(
        join_request(&wire).ok().unwrap().authentication,
        Authentication::Wpa3Sae
    ));
    store(&mut wire, 0x14, 0x2000);
    assert!(matches!(
        join_request(&wire),
        Err(JoinResult::UnsupportedAuthentication)
    ));
    store(&mut wire, 0x14, 8);
    wire[0x21c] = 1;
    assert!(invalid(&wire));
    wire[0x21c] = 2;
    store(&mut wire, 0x214, u32::MAX);
    assert!(invalid(&wire));
}

#[test]
#[allow(
    unsafe_code,
    reason = "Boot scan delivery reuses its output storage for each synchronous event"
)]
fn beacon_events() {
    let ies = [0, 3, b'P', b'i', b'5', 1, 1, 0x82];
    let mut record = [0; 128 + 8];
    store(&mut record, 0, 109);
    store(&mut record, 4, 136);
    record[8..14].copy_from_slice(&BSSID);
    record[14] = 100;
    record[16..18].copy_from_slice(&0x431u16.to_le_bytes());
    record[18] = 3;
    record[19..22].copy_from_slice(SSID);
    record[72..74].copy_from_slice(&0xe16au16.to_le_bytes());
    record[78..80].copy_from_slice(&(-40i16).to_le_bytes());
    record[80] = -93i8 as u8;
    record[88] = 104;
    record[96] = 4;
    record[116] = 128;
    store(&mut record, 120, ies.len() as u32);
    record[124] = 53;
    record[128..].copy_from_slice(&ies);
    let mut bss = station::parse_bss(&record, None).unwrap();
    assert_eq!(
        (bss.beacon_interval, bss.phy_noise, bss.snr),
        (100, -93, 53)
    );
    let mut storage = [MaybeUninit::new(0x5a); BEACON_HEADER + BEACON_IE_MAX];
    assert_eq!(
        write_beacon(&bss, &mut storage[..BEACON_HEADER + ies.len() - 1]),
        0
    );
    // SAFETY: A short write leaves the initialized sentinel untouched.
    assert_eq!(unsafe { storage[0].assume_init() }, 0x5a);

    let mut capture = |completed: &mut bool,
                       result: Option<&station::ScanBss<'_>>,
                       status,
                       receiver: &mut Vec<(u32, Vec<u8>)>| {
        let event = scan_event(completed, result, status, &mut storage);
        if event.bytes != 0 {
            assert!(receiver.len() < 3);
            // SAFETY: All bytes start initialized. The receiver copies each emitted prefix immediately.
            let bytes = unsafe { storage[..event.bytes as usize].assume_init_ref() };
            receiver.push((event.kind, bytes.to_vec()));
        }
    };
    let mut completed = false;
    let mut receiver = Vec::new();
    capture(&mut completed, Some(&bss), 0, &mut receiver);
    bss.chanspec = 0x100b;
    bss.control_channel = 0;
    bss.firmware_flags = 0x10; // Firmware lacks an RSSI measurement.
    capture(&mut completed, Some(&bss), 0, &mut receiver);
    bss.chanspec = 0x8010; // The radio has no 6 GHz scan output.
    capture(&mut completed, Some(&bss), 0, &mut receiver);
    capture(&mut completed, None, scan_status(4), &mut receiver);
    capture(&mut completed, None, 0, &mut receiver);
    assert_eq!(receiver.len(), 3);
    assert_eq!(
        (receiver[0].0, receiver[1].0, receiver[2].0),
        (0xc9, 0xc9, 0xed)
    );
    let beacon = &receiver[0].1;
    assert_eq!(beacon.len(), BEACON_HEADER + ies.len());
    assert_eq!(load_le32(beacon, 0), ies.len() as u32);
    assert_eq!(load_le16(beacon, 4), 0xe16a);
    assert_eq!(&beacon[6..9], SSID);
    assert_eq!((beacon[0x26], beacon[0x27]), (3, 104));
    assert_eq!(&beacon[0x29..0x2f], &BSSID);
    assert_eq!(load_le32(beacon, 0x30), -40i32 as u32);
    assert_eq!(load_le16(beacon, 0x34), -93i16 as u16);
    assert_eq!(load_le16(beacon, 0x36), 53);
    assert_eq!(load_le16(beacon, 0x38), 100);
    assert_eq!(load_le16(beacon, 0x3a), 0x431);
    assert_eq!(load_le32(beacon, 0x40), 0x7042);
    assert_eq!(load_le32(&receiver[1].1, 0x40), 0x3002);
    assert_eq!(&beacon[BEACON_HEADER..], ies);
    assert_eq!(receiver[1].1[0x27], 11);
    assert_eq!(receiver[2].1, 0xe082_0404u32.to_le_bytes());
    assert_eq!(scan_status(0), 0);
    assert_eq!(scan_status(256), 0xe3ff_8100);
    let mut empty = Vec::new();
    let mut completed = false;
    capture(&mut completed, None, 0, &mut empty);
    assert_eq!(empty.len(), 1);
    assert_eq!(empty[0].0, 0xed);
    assert_eq!(load_le32(&empty[0].1, 0), 0);
}
