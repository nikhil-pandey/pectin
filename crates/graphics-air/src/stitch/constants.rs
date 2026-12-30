//! Function-constant declarations and MTLFunctionConstantValues resolution.

use super::{Error, MAX_OPS, Module, Result, Value};
use crate::metadata::SCALARS;
use crate::storage::{Allocation, Storage};
use core::mem::MaybeUninit;

pub(super) const NAME_MAX: usize = 64;
pub(crate) const LIMIT: usize = 128;
pub(crate) const WIDTH: usize = 16;

#[derive(Clone, Copy, Default)]
pub(super) struct Declaration<'m> {
    pub name: &'m [u8],
    pub index: u32,
    pub data_type: u32,
    pub size: u32,
    pub required: bool,
}

pub(super) struct Constant<'a> {
    pub name: &'a [u8],
    pub index: i32,
    pub data_type: u32,
    pub size: u32,
    pub bytes: Option<&'a [u8]>,
}

pub(super) fn constant_type(name: &[u8]) -> (u32, u32) {
    let (name, width) = match name {
        [base @ .., width @ b'2'..=b'4'] => (base, u32::from(width - b'0')),
        _ => (name, 1),
    };
    for &(key, dt, bytes) in SCALARS {
        if name == key {
            return (dt + width - 1, bytes * width);
        }
    }
    (0, 0)
}

#[cfg(not(feature = "hosted"))]
pub(super) fn type_size(data_type: u32) -> u32 {
    for &(_, dt, bytes) in SCALARS {
        if (dt..dt + 4).contains(&data_type) {
            return bytes * (data_type - dt + 1);
        }
    }
    0
}

const MEMORY: Error<'static> = Error::Constants(b"out of memory");
const MALFORMED: Error<'static> = Error::Constants(b"malformed !air.function_constants entry");

pub(super) fn declarations<'m>(
    module: &'m Module,
    mut store: impl FnMut(usize, Declaration<'m>),
) -> Result<'m, usize> {
    let scratch = Storage::default();
    let nodes = module
        .named(c"air.function_constants", &scratch)
        .map_err(|_| MEMORY)?;
    for (position, node) in nodes.iter().enumerate() {
        let mut record = [Value::default(); MAX_OPS];
        let [_, ty, name, index, rest @ ..] = node.record(&mut record) else {
            return Err(MALFORMED);
        };
        let ty = ty.string().ok_or(MALFORMED)?;
        let name = name.string().ok_or(MALFORMED)?;
        let index = index.int(-1);
        if index < 0 {
            return Err(MALFORMED);
        }
        let (data_type, size) = constant_type(ty);
        if data_type == 0 {
            return Err(Error::Unsupported(name, ty));
        }
        if name.len() >= NAME_MAX {
            return Err(Error::LongName(name));
        }
        store(
            position,
            Declaration {
                name,
                index: index as u32,
                data_type,
                size,
                required: rest.first().is_some_and(|v| v.int(0) != 0),
            },
        );
    }
    Ok(nodes.len())
}

pub(super) fn resolve<'m, 'v>(
    module: &'m Module,
    values: impl Iterator<Item = Constant<'v>>,
    bytes: &mut [[MaybeUninit<u8>; WIDTH]; LIMIT],
) -> Result<'m, [u64; 2]> {
    let scratch = Storage::default();
    let Allocation(records) = scratch.array::<Declaration>(LIMIT).map_err(|_| MEMORY)?;
    let count = declarations(module, |index, declaration| {
        if let Some(slot) = records.get_mut(index) {
            *slot = declaration;
        }
    })?;
    let declared = records.get(..count).ok_or(Error::Limit(count))?;
    let mut set = [0u64; 2];
    for value in values {
        let Some(&key) = declared.iter().find(|key| {
            if value.name.is_empty() {
                value.index >= 0 && value.index as u32 == key.index
            } else {
                value.name == key.name
            }
        }) else {
            continue; // Metal ignores constants belonging to another function.
        };
        let index = key.index as usize;
        let mismatch = Error::Mismatch(key, value.data_type, value.size);
        if value.data_type != key.data_type || value.size != key.size || index >= LIMIT {
            return Err(mismatch);
        }
        let data = value
            .bytes
            .filter(|v| v.len() == key.size as usize && v.len() <= WIDTH)
            .ok_or(mismatch)?;
        set[index / 64] |= 1 << (index % 64);
        bytes[index][..data.len()].write_copy_of_slice(data);
        bytes[index][data.len()..].fill(MaybeUninit::new(0));
    }
    for key in declared {
        let index = key.index as usize;
        if key.required && index < LIMIT && set[index / 64] & (1 << (index % 64)) == 0 {
            return Err(Error::Required(key.name));
        }
    }
    Ok(set)
}
