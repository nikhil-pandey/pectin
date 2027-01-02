//! ACT wiring and defaults from tests/drivers/led_tree_test.cpp at dafd44e7.

use super::discover;
use pectin_platform_firmware::Tree;
use std::fs::File;
use std::io::Read;
use std::vec::Vec;

#[test]
#[ignore = "requires local Pi firmware via tests/drivers/run_header_tests.sh"]
fn firmware_tree() {
    let path = std::env::var_os("PECTIN_LED_DTB").expect("firmware tree path");
    let expected = std::env::var("PECTIN_LED_EXPECTED").expect("valid,pin,low,trigger,start");
    let mut bytes = Vec::new();
    File::open(&path)
        .expect("open firmware tree")
        .take(1 << 20)
        .read_to_end(&mut bytes)
        .expect("read firmware tree");
    let config = Tree::from_bytes(&bytes).map(discover).unwrap_or_default();
    let actual = std::format!(
        "{},{},{},{},{}",
        u8::from(config.valid),
        config.pin,
        u8::from(config.active_low),
        config.trigger as u8,
        config.start as u8,
    );
    assert_eq!(actual, expected, "{path:?}");
}
