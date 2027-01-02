//! Independent TMU selection and resource masks from the pre-port mfcs.c.
//! The native workload supplies the original instructions to both scans.
use super::{DRAW_UNITS, Key, SLOTS, Unit, Usage};
use crate::texture::format::{Format, UNSUPPORTED};

mod rounding;

#[derive(Clone, Copy, Default)]
pub(crate) struct Probe {
    pub op: u32,
    pub format: u32,
    pub slot: u32,
    pub sampler: u32,
    pub components: u32,
    pub capacity: u32,
    pub dimension: u32,
    pub result: u32,
    pub key: Key,
    pub compute: bool,
    pub forbidden: bool,
    pub unbound_zero: bool,
    pub no_units: bool,
    pub array: bool,
    pub shadow: bool,
    pub offset: bool,
    pub minimum: bool,
    pub base: bool,
}

impl Probe {
    fn initial() -> Self {
        Self {
            format: 70,
            slot: 3,
            sampler: 2,
            components: 2,
            dimension: 1,
            result: 160,
            capacity: 24,
            key: Key {
                used: 1,
                normalized: 1,
                ..Key::default()
            },
            ..Self::default()
        }
    }

    pub(crate) fn wide() -> Self {
        let mut p = Self::initial();
        p.components = 5;
        p.key.min_linear = 1;
        p.key.mag_linear = 1;
        p
    }

    pub(crate) fn sampled(self) -> bool {
        self.op <= 3
    }

    pub(crate) fn channels(self) -> u32 {
        if matches!(self.op, 8 | 9) {
            2
        } else if self.op == 11 || self.shadow {
            1
        } else {
            4
        }
    }

    fn eligible(self) -> bool {
        (self.sampled() || self.op == 4)
            && !self.array
            && !self.shadow
            && self.dimension == 1
            && self.result == 160
            && !self.offset
            && !self.minimum
    }

    pub(crate) fn sampler_key(self, keys: &[Key]) -> Option<Key> {
        keys.get(self.sampler as usize)
            .copied()
            .filter(|key| key.used != 0)
    }

    pub(crate) fn select(
        self,
        state: &mut State,
        format: &Format,
        keys: &[Key],
        capacity: u32,
    ) -> Option<Selection> {
        if self.no_units || self.forbidden || format.tmu == UNSUPPORTED || !self.eligible() {
            return None;
        }
        let wide = format.wide != 0;
        let (sampler, key) = if self.sampled() {
            let key = self.sampler_key(keys)?;
            if wide && (key.min_linear != 0 || key.mag_linear != 0) {
                return None;
            }
            (self.sampler as u8, key)
        } else {
            (0xff, Key::default())
        };
        let unit = Unit {
            texture: self.slot as u8,
            sampler,
        };
        let used = state.count as usize;
        let index = match state.units[..used]
            .iter()
            .position(|candidate| *candidate == unit)
        {
            Some(index) => index,
            None => {
                let max = if capacity == 0 { 24 } else { capacity };
                if state.count >= max {
                    return None;
                }
                state.units[used] = unit;
                state.count += 1;
                used
            }
        };
        if self.compute {
            let base_only = self.op == 4 && self.base;
            state.fetches[usize::from(!base_only)] |= 1 << self.slot;
        }
        if wide {
            state.wide |= 1 << index;
        }
        let rect = self.sampled() && key.normalized == 0;
        let zero = self.compute && self.op == 0;
        Some(Selection {
            index: index as u8,
            key,
            rect,
            zero,
            quantize: (self.op == 2 || zero) && key.mip == 2,
            round: self.sampled() && key.min_linear != 0 && key.mag_linear != 0,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Selection {
    pub index: u8,
    key: Key,
    pub rect: bool,
    pub zero: bool,
    pub quantize: bool,
    pub round: bool,
}

#[derive(PartialEq)]
pub(crate) struct State {
    pub units: [Unit; DRAW_UNITS],
    pub fetches: [u32; 2],
    pub count: u32,
    pub wide: u32,
    pub mips: u32,
    pub usage: Usage,
    pub progress: bool,
    pub failed: bool,
    pub error: [u8; 256],
}

impl State {
    pub(crate) fn new(usage: Usage) -> Self {
        Self {
            units: [Unit {
                texture: 0,
                sampler: 0,
            }; DRAW_UNITS],
            fetches: [0; 2],
            count: 0,
            wide: 0,
            mips: 0,
            usage,
            progress: false,
            failed: false,
            error: [0; 256],
        }
    }
    pub(crate) fn fail(&mut self, diagnostic: impl AsRef<str>) -> bool {
        let bytes = diagnostic.as_ref().as_bytes();
        self.error[..bytes.len()].copy_from_slice(bytes);
        self.error[bytes.len()] = 0;
        self.failed = true;
        false
    }
}

pub(crate) fn combine(resources: Usage, mut units: Usage) -> Usage {
    units.textures = resources.textures | (1 << 31);
    units.samplers = resources.samplers | (1 << 31);
    units
}

pub(crate) fn scan(probes: &[Probe]) -> Usage {
    let mut usage = Usage {
        textures: 1 << 31,
        samplers: 1 << 31,
        ..Usage::default()
    };
    let mut bad = 0;
    let mut bad_samplers = 0;
    for &p in probes {
        let slot = (p.slot & 31) as usize;
        let texture = 1 << slot;
        let sampler = 1 << (p.sampler & 31);
        usage.textures |= texture;
        if !matches!(p.op, 4 | 5 | 8 | 11) {
            usage.samplers |= sampler;
        }
        usage.tmu_textures |= texture;
        if p.sampled() || p.op == 9 {
            usage.tmu_samplers |= sampler;
            if slot < SLOTS {
                usage.pairs[slot] |= sampler;
            }
        }
        if p.op != 8 && !p.eligible() {
            bad |= texture;
            if p.sampled() || p.op == 9 {
                bad_samplers |= sampler;
            }
        }
    }
    // A sampler shared with a memory-path slot keeps its full key.
    for &p in probes {
        if bad & (1 << (p.slot & 31)) != 0 {
            bad_samplers |= 1 << (p.sampler & 31);
        }
    }
    usage.tmu_textures &= !bad;
    usage.tmu_samplers &= !bad_samplers;
    let mut pairs = [0; 25];
    let mut count = 0;
    for &p in probes {
        if count > 24 || usage.tmu_textures & (1 << (p.slot & 31)) == 0 || p.op == 8 {
            continue;
        }
        let pair = (p.slot << 8) | if p.op == 4 { 0xff } else { p.sampler };
        if !pairs[..count].contains(&pair) {
            pairs[count] = pair;
            count += 1;
        }
    }
    if count > probes[0].capacity as usize {
        usage.tmu_textures = 0;
        usage.tmu_samplers = 0;
    }
    usage
}

pub(crate) fn probes(mut compare: impl FnMut(&[Probe])) {
    let initial = Probe::initial();
    let mut p = initial;
    let clamps = [
        (0, 4095),
        (0, 0),
        (128, 128),
        (512, 512),
        (385, 639),
        (384, 640),
        (385, 640),
        (385, 641),
        (900, 256),
        (4095, 4095),
    ];
    for op in [0, 2, 1, 3] {
        p.op = op;
        for (i, (min, max)) in clamps.into_iter().enumerate() {
            p.key.lod_min = min;
            p.key.lod_max_c = 4095 - max;
            for mode in 0..16 {
                p.compute = mode & 1 != 0;
                p.key.normalized = (mode >> 1) & 1;
                p.key.min_linear = (mode >> 2) & 1;
                p.key.mag_linear = (mode >> 3) & 1;
                p.components = 2 + (i % 3) as u32;
                for mip in 0..3 {
                    p.key.mip = mip;
                    compare(&[p]);
                }
            }
        }
    }
    for (i, op) in [0, 2, 1, 3, 4, 5, 8, 11, 9, 10, 12].into_iter().enumerate() {
        for mode in 0..20 {
            let mut p = Probe {
                op,
                compute: !i.is_multiple_of(2),
                ..initial
            };
            if op == 5 {
                if mode >= 18 {
                    continue;
                }
                p.dimension = 8;
            }
            match mode {
                0 => (),
                1 => p.format = 0,
                2 => {
                    p.format = 0;
                    p.unbound_zero = true;
                }
                3 => {
                    p.slot = 16;
                    p.unbound_zero = true;
                }
                4 => p.key.used = 0,
                5 => p.sampler = 16,
                6 => p.sampler = 24,
                7 => {
                    p.format = 115;
                    p.key.min_linear = 1;
                }
                8 => {
                    p.format = 170;
                    p.forbidden = true;
                }
                9 => {
                    p.format = 13;
                    p.result = 36;
                }
                10 => p.format = 13,
                11 => p.result = 144,
                12 => {
                    p.array = true;
                    p.components = 3;
                }
                13 => {
                    p.shadow = true;
                    p.format = 252;
                }
                14 => p.no_units = true,
                15 => p.offset = true,
                16 => p.minimum = true,
                17 => p.base = true,
                18 => {
                    p.dimension = 0;
                    p.components = 1;
                }
                19 => {
                    p.dimension = 2;
                    p.components = 3;
                }
                _ => unreachable!(),
            }
            compare(&[p]);
        }
    }

    // Repeated units at capacity, shared samplers, fetch-only units and
    // sequences long enough to exhaust even the largest table.
    let mut sequence = [initial; 26];
    for (i, p) in sequence.iter_mut().enumerate() {
        p.compute = true;
        p.slot = i as u32 % 16;
        p.sampler = i as u32 / 16;
        p.format = if i.is_multiple_of(2) { 70 } else { 115 };
    }
    for capacity in [0, 1, 16, 24] {
        sequence[0].capacity = capacity;
        for count in 1..=sequence.len() {
            compare(&sequence[..count]);
        }
    }
    sequence[0].capacity = 2;
    sequence[2] = sequence[0];
    sequence[3] = sequence[1];
    sequence[3].op = 4;
    sequence[3].base = true;
    compare(&sequence[..4]);
    sequence[0].capacity = 3;
    sequence[4] = sequence[3];
    sequence[4].base = false;
    compare(&sequence[..5]);
    sequence[5].offset = true;
    compare(&sequence[..6]);
}
