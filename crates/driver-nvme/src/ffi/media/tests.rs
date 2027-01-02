//! IOBlockStorageDevice fixture from tests/drivers/media_host_test.cpp at 62521ff7.
use super::{Device, Media, install, install_fixture};
use core::ffi::{CStr, c_char};
use core::ptr;

// Check the method type before calling it so a misplaced slot fails the
// fixture without invoking an incompatible function pointer.
pub(super) type Table = [Option<&'static dyn core::any::Any>; 326];

fn get<T: Copy + 'static>(table: &Table, slot: usize) -> T {
    *table[slot].unwrap().downcast_ref::<T>().unwrap()
}

pub(super) struct Disk {
    blocks: u64,
    attached: bool,
    present: bool,
    cache: bool,
}

impl Device for Disk {
    fn describe(&self) -> Media {
        Media {
            vendor: c"NVMe".as_ptr(),
            product: c"SSD".as_ptr(),
            revision: c"1.4".as_ptr(),
            details: c"Internal".as_ptr(),
            blocks: self.blocks,
            sector: 4096,
            attached: self.attached,
            present: self.present,
            cache: self.cache,
        }
    }

    fn flush(&self) -> i32 {
        if self.present {
            0
        } else {
            0xe000_02d8u32 as i32
        }
    }
}

#[test]
fn block_service() {
    let mut native = [0; 326];
    install(&mut native);
    let mut table = [None; 326];
    install_fixture(&mut table);
    assert_eq!(
        native.map(|slot| slot != 0),
        table.map(|slot| slot.is_some())
    );
    assert_eq!(table.iter().filter(|slot| slot.is_some()).count(), 20);
    assert!(table[291].is_none());

    // All slot numbers, output defaults and return codes below are the
    // original independent expectations, including the high block bit.
    const BAD_ARGUMENT: i32 = 0xe000_02c2u32 as i32;
    const UNSUPPORTED: i32 = 0xe000_02c7u32 as i32;
    type Text = unsafe fn(&Disk) -> *const c_char;
    type Capacity = unsafe fn(&Disk, *mut u64, u32) -> u32;
    type Number = unsafe fn(&Disk, *mut u64) -> i32;
    type Flag = unsafe fn(&Disk, *mut bool) -> i32;
    type State = unsafe fn(&Disk, *mut bool, *mut bool) -> i32;
    type Eject = unsafe fn(&Disk) -> i32;
    type Format = unsafe fn(&Disk, u64) -> i32;
    type Sync = unsafe fn(&Disk, u64, u64, u32) -> i32;

    // SAFETY: install_fixture writes exactly these Rust method signatures.
    // The fixture keeps each output and the mock disk live until return.
    unsafe {
        let vendor = get::<Text>(&table, 277);
        let capacities = get::<Capacity>(&table, 274);
        let block_size = get::<Number>(&table, 281);
        let last_block = get::<Number>(&table, 284);
        let state = get::<State>(&table, 285);
        let eject = get::<Eject>(&table, 272);
        let format = get::<Format>(&table, 273);
        let sync = get::<Sync>(&table, 296);

        for bits in 0..16 {
            let disk = Disk {
                attached: bits & 1 != 0,
                present: bits & 3 == 3,
                cache: bits & 4 != 0,
                blocks: if bits & 8 != 0 { 0x1_0000_0001 } else { 0 },
            };
            assert_eq!(CStr::from_ptr(vendor(&disk)), c"NVMe");
            let mut number = 42;
            assert_eq!(capacities(&disk, ptr::null_mut(), 1), 0);
            assert_eq!(capacities(&disk, &mut number, 0), 0);
            assert_eq!(number, 42);
            assert_eq!(capacities(&disk, &mut number, 1), u32::from(disk.attached));
            assert_eq!(
                number,
                if disk.attached {
                    disk.blocks * 4096
                } else {
                    42
                }
            );
            assert_eq!(block_size(&disk, ptr::null_mut()), BAD_ARGUMENT);
            assert_eq!(
                block_size(&disk, &mut number),
                if disk.attached { 0 } else { BAD_ARGUMENT }
            );
            assert_eq!(number, if disk.attached { 4096 } else { 42 });
            let valid = disk.attached && disk.blocks != 0;
            assert_eq!(
                last_block(&disk, &mut number),
                if valid { 0 } else { BAD_ARGUMENT }
            );
            if valid {
                assert_eq!(number, 0x1_0000_0000);
            }
            let mut present = true;
            let mut changed = true;
            assert_eq!(state(&disk, &mut present, &mut changed), 0);
            assert_eq!(present, disk.present);
            assert!(!changed);
            assert_eq!(state(&disk, ptr::null_mut(), ptr::null_mut()), 0);
            assert_eq!(eject(&disk), UNSUPPORTED);
            assert_eq!(format(&disk, 1), UNSUPPORTED);
            assert_eq!(sync(&disk, 0, 0, 0), disk.flush());
            for (slot, expected) in [
                (282, false),
                (287, false),
                (289, disk.cache),
                (283, false),
                (288, false),
            ] {
                let query = get::<Flag>(&table, slot);
                let mut value = !expected;
                assert_eq!(query(&disk, &mut value), 0);
                assert_eq!(value, expected);
                assert_eq!(query(&disk, ptr::null_mut()), 0);
            }
        }
    }
}
