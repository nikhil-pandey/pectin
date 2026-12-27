//! Fragment shader variants for draws that repeatedly supply the same zeros and ones.

pub(crate) const MAX_FIELDS: usize = 128;
pub(crate) type Fields = [Field; MAX_FIELDS];
pub(crate) type Key = [u8; MAX_FIELDS / 4];

#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Field {
    offset: u16,
    buffer: u8,
    bytes: u8,
}

#[repr(C)]
pub(crate) struct Wanted {
    values: Key,
    draws: u32,
}

const _: () = {
    use core::mem::{align_of, offset_of, size_of};
    assert!(size_of::<Field>() == 4 && align_of::<Field>() == 2);
    assert!(
        offset_of!(Field, offset) == 0
            && offset_of!(Field, buffer) == 2
            && offset_of!(Field, bytes) == 3
    );
    assert!(size_of::<Wanted>() == 36 && align_of::<Wanted>() == 4);
    assert!(offset_of!(Wanted, values) == 0 && offset_of!(Wanted, draws) == 32);
};

impl Field {
    fn new(buffer: u64, offset: u64, bytes: u32) -> Option<Self> {
        if buffer >= 31 || offset >= 4096 || !(1..=4).contains(&bytes) {
            return None;
        }
        Some(Self {
            offset: offset as u16,
            buffer: buffer as u8,
            bytes: bytes as u8,
        })
    }
}

pub(crate) fn record(
    fields: &mut Fields,
    count: &mut u32,
    buffer: u64,
    base: u64,
    bytes: u32,
    components: u8,
) {
    for c in 0..components {
        let n = *count as usize;
        if n >= MAX_FIELDS {
            break;
        }
        let offset = base.wrapping_add(u64::from(c) * u64::from(bytes));
        if let Some(field) = Field::new(buffer, offset, bytes)
            && !fields[..n].contains(&field)
        {
            fields[n] = field;
            *count += 1;
        }
    }
}

const ANY: u8 = 0;
const ZERO: u8 = 1;
const ONE_FLOAT: u8 = 2;
const ONE_INT: u8 = 3;

pub(crate) fn known(
    fields: &Fields,
    count: u32,
    key: &Key,
    buffer: u64,
    offset: u64,
    bytes: u32,
) -> u8 {
    let Some(field) = Field::new(buffer, offset, bytes) else {
        return ANY;
    };
    match fields.iter().take(count as usize).position(|f| *f == field) {
        Some(i) => (key[i / 4] >> (i % 4 * 2)) & 3,
        None => ANY,
    }
}

pub(crate) fn pack(fields: &Fields, count: u32, words: &[u32; MAX_FIELDS], key: &mut Key) -> bool {
    let mut any = false;
    for (i, field) in fields.iter().take(count as usize).enumerate() {
        let value = match (field.bytes, words[i]) {
            (_, 0) => ZERO,
            (4, 0x3f800000) | (2, 0x3c00) => ONE_FLOAT,
            (_, 1) => ONE_INT,
            _ => continue,
        };
        key[i / 4] |= value << (i % 4 * 2);
        any = true;
    }
    any
}

pub(crate) fn want(wanted: &mut [Wanted; 8], versions: &mut u32, key: &Key) -> bool {
    if *versions >= 16 {
        return false;
    }
    let mut least = 0;
    for i in 0..wanted.len() {
        if wanted[i].draws != 0 && wanted[i].values == *key {
            wanted[i].draws = wanted[i].draws.wrapping_add(1);
            if wanted[i].draws < 8 {
                return false;
            }
            wanted[i].draws = 0;
            *versions += 1;
            return true;
        }
        if wanted[i].draws < wanted[least].draws {
            least = i;
        }
    }
    wanted[least] = Wanted {
        values: *key,
        draws: 1,
    };
    false
}
