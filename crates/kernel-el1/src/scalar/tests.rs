//! The two-page scalar and load-extension cases in tests/cpu/platform.c at 15eaedfa.

use crate::arithmetic::extend_load;

type Pages = [[u8; 4096]; 2];

// Reverse the physical pages so the first translation ends above the second.
fn resolve(address: u64, store: bool, fail: bool) -> Result<(usize, usize), u32> {
    assert!(address < 8192);
    if address < 4096 {
        Ok((1, address as usize))
    } else if fail {
        Err(if store { 2 } else { 1 })
    } else {
        Ok((0, (address - 4096) as usize))
    }
}

fn access(
    pages: &mut Pages,
    address: u64,
    width: u32,
    store: bool,
    value: &mut u64,
    fail: bool,
) -> Result<(), u32> {
    super::access(
        address,
        width,
        store,
        value,
        |address| resolve(address, store, fail),
        |(page, base), offset, count, word| {
            let start = base + offset as usize;
            let bytes = &mut pages[page][start..start + count as usize];
            if store {
                bytes.copy_from_slice(&word.to_le_bytes()[..bytes.len()]);
            } else {
                let mut loaded = [0; 8];
                loaded[..bytes.len()].copy_from_slice(bytes);
                *word = u64::from_le_bytes(loaded);
            }
        },
    )
}

#[test]
fn scalars() {
    for width in [1, 2, 4, 8] {
        for address in 4080..4104 {
            let mut pages = [[0; 4096]; 2];
            let mut value = 0x9876_5432_10ab_cdef;
            let mut got = 0;
            if address < 4096 && address + u64::from(width) > 4096 {
                assert_eq!(
                    access(&mut pages, address, width, true, &mut value, true),
                    Err(2)
                );
                assert_eq!(
                    access(&mut pages, address, width, false, &mut got, true),
                    Err(1)
                );
                assert!(pages[1][address as usize..].iter().all(|&byte| byte == 0));
            }
            access(&mut pages, address, width, true, &mut value, false).unwrap();
            let mut expected = [0; 8];
            expected[..width as usize].copy_from_slice(&value.to_le_bytes()[..width as usize]);
            access(&mut pages, address, width, false, &mut got, false).unwrap();
            assert_eq!(got, u64::from_le_bytes(expected));
            for index in 0..width {
                let (page, byte) = resolve(address + u64::from(index), false, false).unwrap();
                assert_eq!(pages[page][byte], (value >> (index * 8)) as u8);
            }
        }
    }
    assert_eq!(extend_load(0x80, 1, 2), (-128i64) as u64);
    assert_eq!(extend_load(0x8001, 2, 3), 0xffff_8001);
    assert_eq!(extend_load(0xffff_ffff, 4, 2), u64::MAX);
    assert_eq!(extend_load(0xffff_ffff, 4, 1), 0xffff_ffff);
}
