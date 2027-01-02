//! Bluetooth descriptor cases from tests/wifi/test_wifi_sdio.cpp at 751833ff.
use super::valid_descriptor;

#[test]
fn bluetooth_handoff() {
    const ADDRESS: u32 = 0x42ef_0000;
    const SIZE: u32 = 63_806;
    const CRC32: u32 = 0x4e8b_3271;
    let mut data = [0; 24];
    data[..4].copy_from_slice(&ADDRESS.to_le_bytes());
    data[8..12].copy_from_slice(&SIZE.to_le_bytes());
    data[16..20].copy_from_slice(&CRC32.to_le_bytes());
    assert!(valid_descriptor(&data, ADDRESS, SIZE, CRC32));
    assert!(!valid_descriptor(&data[..23], ADDRESS, SIZE, CRC32));
    for byte in [0, 4, 8, 12, 16, 20] {
        let mut wrong = data;
        wrong[byte] ^= 0x80;
        assert!(!valid_descriptor(&wrong, ADDRESS, SIZE, CRC32));
    }
}
