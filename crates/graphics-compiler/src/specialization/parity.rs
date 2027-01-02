//! Fragment specialization from mfcs.c at 4a3868b with NIR and buffer
//! access factored out. The reference retains the original field search,
//! two-bit value packing and eight-entry frequency table.
use super::*;

const EMPTY: Field = Field {
    offset: 0,
    buffer: 0,
    bytes: 0,
};

fn request(history: &mut [Wanted; 8], versions: &mut u32, key: Key) -> bool {
    if *versions >= 16 {
        return false;
    }
    let mut at = 0;
    for i in 0..8 {
        if history[i].draws != 0 && history[i].values == key {
            history[i].draws += 1;
            if history[i].draws < 8 {
                return false;
            }
            history[i].draws = 0;
            *versions += 1;
            return true;
        }
        if history[i].draws < history[at].draws {
            at = i;
        }
    }
    history[at].values = key;
    history[at].draws = 1;
    false
}

pub(crate) fn specialization() {
    let mut fields = [EMPTY; 128];
    let mut reference = [EMPTY; 128];
    let mut count = 0;
    let mut n = 0;
    for buffer in [31, u64::MAX, 30, 0, 1, 2] {
        for base in [u64::MAX, 4095, 4096, 0, 0, 7, 11, 25, 128, 256] {
            for bytes in 0..=5 {
                for c in 0..4 {
                    let offset = base.wrapping_add(c * u64::from(bytes));
                    if buffer < 31 && offset < 4096 && bytes != 0 && bytes <= 4 && n < 128 {
                        let field = Field {
                            offset: offset as u16,
                            buffer: buffer as u8,
                            bytes: bytes as u8,
                        };
                        if !reference[..n].contains(&field) {
                            reference[n] = field;
                            n += 1;
                        }
                    }
                }
                record(&mut fields, &mut count, buffer, base, bytes, 4);
                assert_eq!(count as usize, n);
                assert_eq!(fields, reference);
            }
        }
    }
    assert_eq!(count, 128);
    let inputs = [0, 1, 0x3c00, 0x3f80_0000, u32::MAX, 2, 0x8000_0000];
    for round in 0..16 {
        let mut expected = [0; 32];
        if round & 1 != 0 {
            expected[0] = 0x55;
        }
        let mut actual = expected;
        let words: [u32; 128] = core::array::from_fn(|i| {
            if round < 14 {
                inputs[(i + round) % 7]
            } else {
                u32::MAX
            }
        });
        let mut any = false;
        for (i, f) in reference.iter().enumerate() {
            let word = words[i];
            let tag = if word == 0 {
                1
            } else if (f.bytes == 4 && word == 0x3f80_0000) || (f.bytes == 2 && word == 0x3c00) {
                2
            } else if word == 1 {
                3
            } else {
                0
            };
            expected[i / 4] |= tag << (i % 4 * 2);
            any |= tag != 0;
        }
        assert_eq!(
            pack(&fields, count, &mut actual, |i, _| Some(words[i])),
            any
        );
        assert_eq!(actual, expected);
        for (i, f) in reference.iter().enumerate() {
            assert_eq!(
                known(
                    &fields,
                    count,
                    &actual,
                    f.buffer.into(),
                    f.offset.into(),
                    f.bytes.into()
                ),
                (expected[i / 4] >> (i % 4 * 2)) & 3
            );
        }
        assert_eq!(known(&fields, count, &actual, 0, 4096, 4), 0);
    }
    let mut wanted = [Wanted {
        values: [0; 32],
        draws: 0,
    }; 8];
    let mut history = wanted;
    let mut actual = 0;
    let mut expected = 0;
    for i in 0..512 {
        let mut key = [0; 32];
        key[31] = if i < 256 { i % 13 } else { i / 8 } as u8;
        assert_eq!(
            want(&mut wanted, &mut actual, &key),
            request(&mut history, &mut expected, key)
        );
        assert_eq!(actual, expected);
        assert_eq!(wanted, history);
    }
    assert_eq!(actual, 16);
}

pub(crate) fn loads() {
    let config = core::array::from_fn::<_, 64, _>(|i| i as u8 + 1);
    for bytes in [1, 2, 4, 8] {
        for n in 1..=16 {
            for at in 0..=config.len() {
                let load = Load {
                    buffer: 0,
                    offset: at as u64,
                    bits: (8 * bytes) as u8,
                    components: n as u8,
                };
                let lanes = load.config(&config, 64);
                let ok = at + n * bytes <= config.len();
                assert_eq!(lanes.is_some(), ok);
                for (i, lane) in lanes.unwrap_or([[255; 8]; 16]).iter().enumerate() {
                    for (j, &byte) in lane.iter().enumerate() {
                        assert_eq!(
                            byte,
                            if !ok {
                                255
                            } else if i < n && j < bytes {
                                config[at + i * bytes + j]
                            } else {
                                0
                            }
                        );
                    }
                }
            }
        }
    }
    let mut fields = [EMPTY; 128];
    fields[0] = Field {
        offset: 8,
        buffer: 1,
        bytes: 4,
    };
    let mut key = [0; 32];
    key[0] = 2;
    let load = || Load {
        buffer: 1,
        offset: 4,
        bits: 32,
        components: 3,
    };
    assert_eq!(&load().values(&fields, 1, &key).unwrap()[..3], &[0, 2, 0]);
    assert!(load().config(&config, 64).is_none());

    use Step::*;
    let mut steps = Vec::new();
    let mut apply = |step| {
        assert!(steps.len() < 16);
        steps.push(step);
        step == Pack
    };
    assert!(!find_fields(249, 250, |_| panic!("below threshold")));
    assert!(find_fields(250, 250, &mut apply));
    assert_eq!(
        steps,
        [
            Clone,
            ConstantFolding,
            DeadControlFlow,
            RemovePhis,
            CopyPropagation,
            DeadCode
        ]
    );
    for hit in [false, true] {
        steps.clear();
        fragment(true, 4, &key, |step| {
            assert!(steps.len() < 16);
            steps.push(step);
            step == Pack || (step == Read && hit)
        });
        if hit {
            assert_eq!(steps, [Read]);
        } else {
            assert_eq!(
                steps,
                [
                    Read,
                    Clone,
                    Config,
                    Values,
                    ConstantFolding,
                    DeadControlFlow,
                    RemovePhis,
                    CopyPropagation,
                    DeadCode,
                    Algebraic,
                    Cse,
                    Pack,
                    Store,
                    Finish
                ]
            );
        }
    }
}
