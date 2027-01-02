//! Firmware, control and Apple80211 cases from tests/wifi/test_wifi_sdio.cpp at 175d7bb3.
use super::{load_le16, load_le32};
use crate::control::{header, match_bcdc, pack_bcdc, pack_header, remaining};
use crate::ffi::decode_descriptor;
use crate::reports::{self, Quality};
use core::mem::MaybeUninit;

#[test]
#[allow(
    unsafe_code,
    reason = "Reports can be written to uninitialized caller storage"
)]
fn native_availability_and_card_capabilities() {
    let powered_on = 0xe082_1803;
    let offline = 0xe000_02d9;
    let mut output = MaybeUninit::new([0x5a; 248]);
    reports::availability(&mut output, true, powered_on);
    // SAFETY: The initialized event is overwritten with a complete record.
    let event = unsafe { output.assume_init_ref() };
    assert_eq!(load_le32(event, 0), 3);
    assert_eq!(load_le32(event, 8), 1);
    assert_eq!(load_le32(event, 16), powered_on);
    assert_eq!(load_le32(event, 4), 0);
    assert_eq!(load_le32(event, 12), 0);
    assert!(event[20..].iter().all(|&byte| byte == 0));
    reports::availability(&mut output, false, offline);
    // SAFETY: Rewriting the event preserves initialization of every byte.
    let event = unsafe { output.assume_init_ref() };
    assert_eq!(load_le32(event, 8), 0);
    assert_eq!(load_le32(event, 16), offline);

    let mut caps = [MaybeUninit::new(0x5a); 29];
    assert!(!reports::capabilities(Some(&mut caps[..27])));
    // SAFETY: The pre-filled short buffer remains initialized.
    assert_eq!(unsafe { caps[0].assume_init() }, 0x5a);
    assert!(!reports::capabilities(None));
    assert!(reports::capabilities(Some(&mut caps)));
    // 26B131 station capabilities include asynchronous scan completion.
    let mut expected = [0; 28];
    expected[..14].copy_from_slice(&[1, 0, 0, 0, 0x4e, 0xe6, 0x61, 0, 0, 0x40, 0, 0, 1, 2]);
    // SAFETY: Every byte started initialized, including the trailing sentinel.
    let bytes = unsafe { caps.assume_init_ref() };
    assert_eq!(&bytes[..28], &expected);
    assert_eq!(bytes[28], 0x5a);
}

#[test]
#[allow(unsafe_code, reason = "RSSI output uses uninitialized byte slots")]
fn native_rssi_response() {
    let mut bytes = [MaybeUninit::new(0x5a); 53];
    assert!(!reports::rssi(Some(&mut bytes[..51]), -39));
    assert!(!reports::rssi(Some(&mut bytes), -128));
    assert!(!reports::rssi(Some(&mut bytes), 0));
    assert!(!reports::rssi(None, -39));
    // SAFETY: All slots are initialized and rejected writes leave them intact.
    let before = unsafe { bytes.assume_init_ref() };
    assert_eq!((before[0], before[51]), (0x5a, 0x5a));
    assert!(reports::rssi(Some(&mut bytes), -39));
    // SAFETY: The report and the sentinel are initialized.
    let data = unsafe { bytes.assume_init_ref() };
    assert_eq!(load_le32(data, 0), 1);
    assert_eq!(load_le32(data, 4), 1);
    assert_eq!(load_le32(data, 8), 0);
    assert_eq!(load_le32(data, 12), 0xffff_ffd9);
    assert_eq!(load_le32(data, 28), 0xffff_ffd9);
    assert_eq!(load_le32(data, 16), 0);
    assert_eq!(load_le32(data, 32), 0);
    assert_eq!(data[52], 0x5a);
}

#[test]
#[allow(
    unsafe_code,
    reason = "Link quality is returned through a caller-owned event"
)]
fn native_link_quality_report() {
    let mut output = MaybeUninit::new([0x5a; 592]);
    let link = |rssi, noise, tx_packets, rx_packets| Quality {
        rssi,
        noise,
        tx_packets,
        rx_packets,
    };
    assert!(reports::quality(&mut output, &link(-63, -92, 7, 9)));
    // SAFETY: Each quality call initializes the whole record, including unknown fields.
    let event = unsafe { output.assume_init_ref() };
    // WCLNetManager::handleLqmUpdate reads these fields to retain the connection.
    assert_eq!(event.len(), 592);
    assert_ne!(event[560], 0);
    assert_ne!(event[561], 0);
    assert_ne!(event[128], 0);
    assert_ne!(load_le32(event, 120), 0);
    assert_eq!(load_le32(event, 108), 7);
    assert_eq!(load_le32(event, 100), 0);
    assert_eq!(load_le32(event, 116), 9);
    assert_eq!((event[0], load_le32(event, 4)), (1, 0xffff_ffc1));
    assert_eq!((event[11], load_le16(event, 12)), (1, 29));
    assert_eq!((event[14], load_le16(event, 16)), (1, 0xffa4));
    for index in [8, 18, 164, 400, 420] {
        assert_eq!(event[index], 0);
    }
    assert!(reports::quality(&mut output, &link(-63, 0, 0, 0)));
    // SAFETY: The second event is initialized even without a noise measurement.
    let event = unsafe { output.assume_init_ref() };
    assert_eq!((event[11], event[14]), (0, 0));
    assert_eq!(load_le32(event, 108), 0);
    assert_eq!(load_le32(event, 116), 0);
    for rssi in [0, -128] {
        assert!(!reports::quality(&mut output, &link(rssi, -92, 1, 1)));
    }
    // SAFETY: Invalid samples also write a complete, cleared record.
    assert_eq!(unsafe { output.assume_init() }, [0; 592]);
}

#[test]
#[allow(
    unsafe_code,
    reason = "Only a successfully published descriptor can be inspected"
)]
fn firmware_descriptor() {
    let property = [
        0, 0, 0xe0, 0x42, 0, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0, 0, 4, 0, 0, 0, 2, 0, 0, 0,
        0x26, 0x39, 0xf4, 0xcb,
    ];
    let decode =
        |data: Option<&[u8]>, out: &mut _| decode_descriptor(data, 0x42e0_0000, 0x000f_0000, out);
    let mut result = MaybeUninit::uninit();
    assert!(decode(Some(&property), &mut result));
    // SAFETY: The decoder returned success and published all five fields.
    let d = unsafe { result.assume_init_ref() };
    assert_eq!(
        (d.bytes, d.binary_bytes, d.nvram_bytes, d.clm_bytes, d.crc32),
        (9, 3, 4, 2, 0xcbf4_3926)
    );
    assert!(!decode(Some(&property[..31]), &mut result));
    assert!(!decode(None, &mut result));
    for changes in [
        &[(3, 0x43)][..],
        &[(12, 1)],
        &[(16, 0), (20, 7)],
        &[(10, 0x10), (18, 0x10)],
        &[(17, 0xff), (18, 0xff), (19, 0xff)],
    ] {
        let mut invalid = property;
        for &(offset, value) in changes {
            invalid[offset] = value;
        }
        assert!(!decode(Some(&invalid), &mut result));
    }
    // SAFETY: Failed decodes do not replace or uninitialize the last good descriptor.
    assert_eq!(unsafe { result.assume_init() }.bytes, 9);
}

#[test]
fn control_headers() {
    let mut frame = [0; 64];
    pack_header(frame.first_chunk_mut().unwrap(), 0x39, 5);
    assert_eq!(
        &frame[..12],
        &[0x39, 0, 0xc6, 0xff, 5, 0, 0, 12, 0, 0, 0, 0]
    );
    frame[9] = 9;
    let h = header(&frame, 2048).unwrap();
    assert_eq!((h.size, h.channel, h.offset, h.credit), (0x39, 0, 12, 9));
    assert!(header(&frame[..11], 2048).is_none());
    for offset in [0x3a, 11] {
        frame[7] = offset;
        assert!(header(&frame, 2048).is_none());
    }
    pack_header(frame.first_chunk_mut().unwrap(), 2049, 255);
    assert!(header(&frame, 2048).is_none());
    pack_header(frame.first_chunk_mut().unwrap(), 512, 255);
    assert!(header(&frame, 2048).is_some());
    frame[2] ^= 1;
    assert!(header(&frame, 2048).is_none());
    for (bytes, tail) in [
        (50, 0),
        (65, 4),
        (576, 512),
        (577, 1024),
        (1601, 1540),
        (2048, 1984),
    ] {
        assert_eq!(remaining(bytes, 2048), tail);
    }
    assert_eq!(remaining(12 + 16 + 2048, 2112), 2048);

    let mut bcdc = pack_bcdc(263, 400, 0x1234, true);
    assert_eq!(
        bcdc,
        [7, 1, 0, 0, 0x90, 1, 0, 0, 2, 0, 0x34, 0x12, 0, 0, 0, 0]
    );
    assert_eq!(match_bcdc(&bcdc, 263, 0x1234), Some((0, true)));
    assert!(match_bcdc(&bcdc[..15], 263, 0x1234).is_none());
    assert!(match_bcdc(&bcdc, 263, 0x1235).is_none());
    assert!(match_bcdc(&bcdc, 262, 0x1234).is_none());
    bcdc[9] = 0x10;
    assert!(match_bcdc(&bcdc, 263, 0x1234).is_none());
    bcdc[9] = 0;
    bcdc[8] |= 1;
    assert_eq!(match_bcdc(&bcdc, 263, 0x1234), Some((0, false)));
    bcdc[12..].copy_from_slice(&0xffff_fffeu32.to_le_bytes());
    assert_eq!(match_bcdc(&bcdc, 263, 0x1234), Some((0xffff_fffe, true)));
}
