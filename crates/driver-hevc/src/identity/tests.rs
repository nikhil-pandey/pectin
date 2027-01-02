//! Local firmware workload from tests/drivers/hevc_identity_test.cpp at d70ea55f.

use super::{Tree, check, probe};
use pectin_platform_firmware::FDT_MAX;
use std::fs::File;
use std::io::Read;
use std::vec::Vec;

#[test]
#[ignore = "requires local Pi firmware via tests/drivers/run_hevc_identity_tests.sh"]
fn firmware_tree() {
    let path = std::env::var_os("PECTIN_HEVC_DTB").expect("firmware tree path");
    let expected = std::env::var("PECTIN_HEVC_EXPECTED").expect("accepted or refused");
    let mut bytes = Vec::new();
    // Preserve oversize rejection even if the first MiB holds a valid tree.
    File::open(&path)
        .expect("open firmware tree")
        .take(FDT_MAX as u64 + 1)
        .read_to_end(&mut bytes)
        .expect("read firmware tree");
    let accepted = Tree::from_bytes(&bytes)
        .is_some_and(|tree| probe::observe(&tree) == 4095 && check(&tree, |_| {}).is_ok());
    let actual = if accepted { "accepted" } else { "refused" };
    assert_eq!(actual, expected, "{path:?}");
}
