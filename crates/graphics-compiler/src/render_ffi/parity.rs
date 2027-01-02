//! Serialized pipeline keys from mfcs.c at 802c3b6. Use native descriptor
//! offsets here so a change to production field selection or order is visible.
use super::*;
use core::ptr::{from_ref, null};

#[repr(C, align(8))]
struct Table([u8; 2064]);

fn expected_key(
    d: &[u8; 720],
    names: [Option<&CStr>; 2],
    modules: [usize; 2],
    tables: [Option<&Table>; 2],
) -> Vec<u8> {
    let mut key = Vec::new();
    for (address, size) in modules.into_iter().zip([8, 32]) {
        key.extend(address.to_ne_bytes());
        key.extend(&d[size..size + 8]);
    }
    for name in names {
        key.extend(name.unwrap_or(c"").to_bytes_with_nul());
    }
    // Eight color records, depth, stencil, sample count, flags and coverage.
    key.extend(&d[72..180]);
    for index in [180, 181, 192, 193, 713, 712, 182, 183, 184, 185] {
        key.push(d[index]);
    }
    key.extend(&d[188..192]);
    for attribute in d[196..324].as_chunks::<8>().0 {
        key.extend(&attribute[..2]);
        key.extend(&attribute[4..]);
    }
    for layout in d[324..696].as_chunks::<12>().0 {
        key.extend(&layout[..5]);
        key.extend(&layout[8..]);
    }
    for table in tables {
        let Some(Table(bytes)) = table else {
            key.extend([0; 16]);
            continue;
        };
        key.extend(&bytes[..16]);
        for (i, row) in bytes[16..].as_chunks::<16>().0.iter().enumerate() {
            if bytes[i / 8] & (1 << (i % 8)) != 0 {
                key.extend(row);
            }
        }
    }
    key
}

pub(crate) fn keys() {
    let mut long = [b'f'; 1051];
    long[1050] = 0;
    let names = [
        None,
        Some(c""),
        Some(c"vertex"),
        Some(c"\xfffragment"),
        Some(CStr::from_bytes_with_nul(&long).unwrap()),
    ];
    for round in 0..512 {
        let mut table: [Table; 2] = core::array::from_fn(|stage| {
            Table(core::array::from_fn(|i| {
                ((stage * 2064 + i) * 31 + round) as u8
            }))
        });
        if round < 256 {
            table[0].0[..16].fill(if round & 8 != 0 { 0 } else { 255 });
            table[1].0[..16].fill(0);
            table[1].0[round / 8 % 16] = 1 << (round % 8);
        }
        let names = [names[round % 5], names[round / 5 % 5]];
        let tables = [
            (round & 2 != 0).then_some(&table[0]),
            (round < 256 || round & 4 != 0).then_some(&table[1]),
        ];
        let modules = table.each_ref().map(|t| {
            if round & 1 != 0 {
                from_ref(t).cast::<c_void>()
            } else {
                null()
            }
        });
        let bytes = core::array::from_fn::<_, 720, _>(|i| (round * 37 + i * 13) as u8);
        // SAFETY: The descriptor holds only plain numbers, raw pointers and
        // MaybeUninit fields. All pointer fields are replaced before use.
        let mut d = unsafe { core::mem::transmute::<[u8; 720], Descriptor>(bytes) };
        [d.vs_name, d.fs_name] = names.map(|name| name.map_or(null(), CStr::as_ptr));
        [d.vs_bitcode, d.fs_bitcode] = modules;
        d.linked.write([null(); 2]);
        [d.vs_constants, d.fs_constants] =
            tables.map(|table| table.map_or(null(), |t| from_ref(t).cast()));
        for disk in [false, true] {
            let addresses = modules.map(|p| if disk { 0 } else { p.addr() });
            let expected = expected_key(&bytes, names, addresses, tables);
            let mut capacity = 1024;
            while capacity < expected.len() {
                capacity *= 2;
            }
            // SAFETY: The names are terminated and both tables have the
            // alignment, length and initialized bytes of native Constants.
            let key = unsafe { share_key(&d, disk) };
            assert!(!key.bytes.is_null());
            assert_eq!((key.len, key.capacity), (expected.len(), capacity));
            // SAFETY: All selected rows were initialized above. Drop this
            // sole allocation after comparing its final byte.
            unsafe {
                assert_eq!(key.as_bytes(), expected);
                release_key(key);
            }
        }
    }
}

pub(crate) fn descriptor() -> Descriptor {
    // SAFETY: A zero descriptor contains only null pointers and numeric zeros.
    unsafe { core::mem::zeroed() }
}

pub(crate) fn inputs(
    stages: render::ShaderInputs,
    d: &Descriptor,
    indirect: bool,
    append: impl FnMut(u8, u8, u8),
) -> render::InputStatus {
    // SAFETY: The descriptor is fully initialized. The callbacks query the
    // current input and record a disjoint local mask without retaining data.
    unsafe { render_inputs(stages, d, || indirect, |loc| loc & 1 != 0, append) }
}
