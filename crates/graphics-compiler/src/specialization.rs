//! Fragment shader variants for draws that repeatedly supply the same zeros and ones.

#[cfg(test)]
pub(crate) mod parity;

pub(crate) const MAX_FIELDS: usize = 128;
pub(crate) type Fields = [Field; MAX_FIELDS];
pub(crate) type Key = [u8; MAX_FIELDS / 4];

#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
#[cfg_attr(test, derive(Debug))]
pub(crate) struct Field {
    offset: u16,
    buffer: u8,
    bytes: u8,
}

#[repr(C)]
#[cfg_attr(test, derive(Debug, PartialEq, Clone, Copy))]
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

    pub(crate) fn read(self, copy: impl FnOnce(usize, usize, &mut [u8]) -> bool) -> Option<u32> {
        let mut word = [0; 4];
        let bytes = word.get_mut(..usize::from(self.bytes))?;
        if bytes.is_empty() || !copy(usize::from(self.buffer), usize::from(self.offset), bytes) {
            return None;
        }
        Some(u32::from_ne_bytes(word))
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

pub(crate) const ANY: u8 = 0;
const ZERO: u8 = 1;
pub(crate) const ONE_FLOAT: u8 = 2;
pub(crate) const ONE_INT: u8 = 3;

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

pub(crate) fn pack(
    fields: &Fields,
    count: u32,
    key: &mut Key,
    mut read: impl FnMut(usize, Field) -> Option<u32>,
) -> bool {
    let mut any = false;
    for (i, &field) in fields.iter().take(count as usize).enumerate() {
        let Some(word) = read(i, field) else {
            continue;
        };
        let value = match (field.bytes, word) {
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

pub(crate) type Config = [u8; 64];
pub(crate) type Constants = [[u8; 8]; 16];
pub(crate) type Values = [u8; 16];

/// A UBO load with a constant buffer index and byte offset.
#[repr(C)]
pub(crate) struct Load {
    buffer: u64,
    offset: u64,
    pub(crate) bits: u8,
    pub(crate) components: u8,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Load>() == 24 && align_of::<Load>() == 8);
    assert!(offset_of!(Load, buffer) == 0 && offset_of!(Load, offset) == 8);
    assert!(offset_of!(Load, bits) == 16 && offset_of!(Load, components) == 17);
};

impl Load {
    pub(crate) fn record(self, fields: &mut Fields, count: &mut u32) {
        record(
            fields,
            count,
            self.buffer,
            self.offset,
            u32::from(self.bits / 8),
            self.components,
        )
    }

    // Configuration bytes replace a whole load or leave it untouched. Each
    // Mesa constant occupies eight bytes, including for narrow loads.
    pub(crate) fn config(self, config: &Config, size: u8) -> Option<Constants> {
        let bytes = usize::from(self.bits / 8);
        if self.buffer != 0 || !(1..=8).contains(&bytes) {
            return None;
        }
        let mut constants = [[0; 8]; 16];
        let lanes = constants.get_mut(..usize::from(self.components))?;
        let source = config
            .get(..usize::from(size))?
            .get(self.offset as usize..)?;
        let source = source.get(..lanes.len() * bytes)?;
        for (lane, data) in lanes.iter_mut().zip(source.chunks_exact(bytes)) {
            lane[..bytes].copy_from_slice(data);
        }
        Some(constants)
    }

    // With known values we can split a load, retaining scalar UBO reads
    // only for the unknown lanes.
    pub(crate) fn values(self, fields: &Fields, count: u32, key: &Key) -> Option<Values> {
        let bytes = u32::from(self.bits / 8);
        let mut values = [ANY; 16];
        let lanes = values.get_mut(..usize::from(self.components))?;
        for (index, value) in lanes.iter_mut().enumerate() {
            let offset = self.offset.wrapping_add(index as u64 * u64::from(bytes));
            *value = known(fields, count, key, self.buffer, offset, bytes);
        }
        lanes.iter().any(|&value| value != ANY).then_some(values)
    }
}

#[repr(u8)]
#[cfg_attr(test, derive(Debug, PartialEq, Clone, Copy))]
pub(crate) enum Step {
    Read = 0,
    Clone = 1,
    Config = 2,
    Values = 3,
    ConstantFolding = 4,
    DeadControlFlow = 5,
    RemovePhis = 6,
    CopyPropagation = 7,
    DeadCode = 8,
    Algebraic = 9,
    Cse = 10,
    Pack = 11,
    Store = 12,
    Finish = 13,
}

fn fold(apply: &mut impl FnMut(Step) -> bool) {
    // Run every pass even after progress. Folding leaves the instructions
    // it replaced, so DCE must remove them before the next iteration.
    loop {
        let mut progress = apply(Step::ConstantFolding);
        progress |= apply(Step::DeadControlFlow);
        progress |= apply(Step::RemovePhis);
        progress |= apply(Step::CopyPropagation);
        progress |= apply(Step::DeadCode);
        if !progress {
            break;
        }
    }
}

pub(crate) fn find_fields(
    instructions: u32,
    threshold: u32,
    mut apply: impl FnMut(Step) -> bool,
) -> bool {
    if instructions < threshold {
        return false;
    }
    apply(Step::Clone);
    fold(&mut apply);
    true
}

pub(crate) fn fragment(cacheable: bool, size: u8, key: &Key, mut apply: impl FnMut(Step) -> bool) {
    let configured = size != 0;
    let stored = configured && cacheable;
    if stored && apply(Step::Read) {
        return;
    }
    apply(Step::Clone);
    let known = key.iter().any(|&byte| byte != 0);
    if configured || known {
        // Folding a branch or loop can expose another constant address.
        // Wait for the dead cases to disappear before the expensive passes.
        loop {
            loop {
                let mut loads = configured && apply(Step::Config);
                loads |= known && apply(Step::Values);
                fold(&mut apply);
                if !loads {
                    break;
                }
            }
            let mut more = apply(Step::Algebraic);
            more |= apply(Step::Cse);
            if !more {
                break;
            }
        }
    }
    if stored {
        if apply(Step::Pack) {
            // Reload the packed shader so the program key matches a disk hit.
            apply(Step::Store);
        }
        apply(Step::Finish);
    }
}
