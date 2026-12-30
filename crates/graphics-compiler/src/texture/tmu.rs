//! Select texture units, determine which shader bindings can share a variant,
//! and emit the V3D adjustments to Metal sampling coordinates.
#![forbid(unsafe_code)]

use super::format::{self, Format, UNSUPPORTED};
use super::sampling::Sample;
use super::{CUBE, INLINE, Key, ONE_D, SLOTS, State, THREE_D, normalize};
use crate::pass::Texture;
use crate::sampling_nir::{Builder, Def};
use core::mem::offset_of;

pub(crate) const DRAW_UNITS: usize = 24;
const FETCH_SAMPLER: u8 = 0xff;
const TWO_D: u8 = 2;

// Mesa tags checked by mfcs_sample.h and mfcs_tmu.h. The resource scan,
// TMU planner and memory sampler consume the same opcode.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Operation {
    Other,
    Tex,
    Txl,
    Bias,
    Gradient,
    Fetch,
    FetchMs,
    Gather,
    Size,
    Levels,
    Lod,
}
use Operation::*;

impl From<u32> for Operation {
    fn from(opcode: u32) -> Self {
        match opcode {
            0 => Tex,
            1 => Bias,
            2 => Txl,
            3 => Gradient,
            4 => Fetch,
            5 => FetchMs,
            8 => Size,
            9 => Lod,
            10 => Gather,
            11 => Levels,
            _ => Other,
        }
    }
}

pub(crate) fn dimension(raw: u32) -> u8 {
    match raw {
        0 => ONE_D,
        1 => TWO_D,
        2 => THREE_D,
        3 => CUBE,
        _ => 0,
    }
}

pub(crate) fn integer_store(base: u32) -> bool {
    matches!(base, 2 | 4)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReturnType {
    Other,
    Float,
    Integer,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct SampleInfo {
    pub(crate) opcode: u32,
    dimension: u32,
    array: bool,
    shadow: bool,
}

#[repr(C)]
pub(crate) struct SampleSources<'a> {
    offset: Option<Def<'a>>,
    comparison: Option<Def<'a>>,
    lod: Option<Def<'a>>,
    bias: Option<Def<'a>>,
    minimum: Option<Def<'a>>,
    coord_components: u8,
    component: u8,
    offset_channels: u8,
    fragment: bool,
}

impl SampleInfo {
    pub(crate) fn lower<'a>(
        self,
        builder: Builder<'a>,
        sampler: Key,
        coord: Def<'a>,
        read: impl FnOnce(bool, bool, bool) -> SampleSources<'a>,
    ) -> Def<'a> {
        let op = Operation::from(self.opcode);
        let explicit_lod = op == Txl;
        let sources = read(self.shadow, explicit_lod, op == Bias);
        Sample {
            builder,
            coord,
            offset: sources.offset,
            comparison: sources.comparison,
            lod: sources.lod,
            bias: sources.bias,
            minimum: sources.minimum,
            sampler,
            dimension: dimension(self.dimension),
            array_channel: if self.array {
                sources.coord_components.wrapping_sub(1)
            } else {
                0
            },
            component: sources.component,
            offset_channels: sources.offset_channels,
            explicit_lod,
            implicit_lod: sources.fragment && matches!(op, Tex | Bias | Lod),
            gather: op == Gather,
            query: op == Lod,
        }
        .lower()
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct TextureFields {
    texture: u32,
    sampler: u32,
    result: u32,
    pub(crate) sample: SampleInfo,
    offset: bool,
    minimum: bool,
}

impl TextureFields {
    pub(crate) fn decode(self) -> Instruction {
        Instruction {
            texture: self.texture,
            sampler: self.sampler,
            op: self.sample.opcode.into(),
            dimension: dimension(self.sample.dimension),
            result: match self.result {
                160 => ReturnType::Float,
                34 | 36 => ReturnType::Integer,
                _ => ReturnType::Other,
            },
            array: self.sample.array,
            shadow: self.sample.shadow,
            offset: self.offset,
            minimum: self.minimum,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Instruction {
    pub(crate) texture: u32,
    pub(crate) sampler: u32,
    op: Operation,
    pub(crate) dimension: u8,
    result: ReturnType,
    array: bool,
    shadow: bool,
    offset: bool,
    minimum: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Unit {
    pub(crate) texture: u8,
    pub(crate) sampler: u8,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Binding {
    state: State,
    levels: u32,
    format: u8,
    owned_bo: u8,
    sampled: bool,
    pub(crate) needs_mips: bool,
}

const _: () = {
    assert!(size_of::<Binding>() == 24 && align_of::<Binding>() == 4);
    assert!(offset_of!(Binding, state) == 0 && offset_of!(Binding, levels) == 16);
    assert!(offset_of!(Binding, format) == 20 && offset_of!(Binding, owned_bo) == 21);
    assert!(offset_of!(Binding, sampled) == 22 && offset_of!(Binding, needs_mips) == 23);
};

impl Binding {
    pub(crate) fn format(&self) -> Option<u32> {
        (self.format != UNSUPPORTED).then_some(u32::from(self.format))
    }

    pub(crate) fn effective(&self, texture: &Texture) -> Texture {
        let mut effective = *texture;
        effective.owned_bo = self.owned_bo;
        effective.levels = self.levels;
        effective
    }

    pub(crate) fn invalid() -> Self {
        Self {
            format: UNSUPPORTED,
            ..Self::default()
        }
    }
}

pub(crate) enum Stage<'a> {
    Compute {
        swizzle: u32,
        base_only: &'a dyn Fn() -> bool,
    },
    Fragment {
        read_only: bool,
    },
}

impl Unit {
    // The render trace uses the original sampler before variant selection.
    // A texture fetch has no sampler and reports -1 for all six fields.
    pub(crate) fn sampler_trace(self, samplers: &[Key; SLOTS + INLINE]) -> [i32; 6] {
        if self.sampler == FETCH_SAMPLER {
            return [-1; 6];
        }
        let key = samplers[usize::from(self.sampler)];
        [
            self.sampler,
            key.min_linear,
            key.mag_linear,
            key.addr_s,
            key.addr_t,
            key.normalized,
        ]
        .map(i32::from)
    }

    pub(crate) fn bind(
        self,
        texture: &Texture,
        samplers: &[Key; SLOTS + INLINE],
        stage: Stage<'_>,
    ) -> Binding {
        let Some(format) = format::lookup(texture.pixel_format).filter(|f| f.tmu != UNSUPPORTED)
        else {
            return Binding::invalid();
        };
        let sampled = self.sampler != FETCH_SAMPLER;
        let key = if sampled {
            let Some(key) = samplers.get(usize::from(self.sampler)) else {
                return Binding::invalid();
            };
            *key
        } else {
            Key::default()
        };
        // Only a compute fetch may prove that no alias needs the other levels.
        // Draws use the original sampler and swizzle before variant simplification.
        let (swizzle, owned_bo, needs_mips) = match stage {
            Stage::Compute { swizzle, base_only } => (
                swizzle,
                texture.owned_bo,
                if sampled { key.mip != 0 } else { !base_only() },
            ),
            Stage::Fragment { read_only } => (
                normalize(texture.swizzle),
                if read_only { texture.owned_bo } else { 0 },
                !sampled || key.mip != 0,
            ),
        };
        Binding {
            state: key.state(sampled, format.swizzle, swizzle),
            levels: if needs_mips {
                texture.levels
            } else {
                texture.levels.min(1)
            },
            format: format.tmu,
            owned_bo,
            sampled,
            needs_mips,
        }
    }
}

#[derive(Default)]
pub(crate) enum Action {
    Tmu,
    Fetch,
    FetchMs,
    Sample,
    Size,
    Levels,
    Lod,
    Zero,
    NoTexture,
    NoSampler,
    NeedsTmu,
    BadRead,
    BadGather,
    #[default]
    BadOperation,
}

#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) action: Action,
    pub(crate) unit: u8,
    pub(crate) sampler: u8,
    pub(crate) wide: bool,
    pub(crate) rect: bool,
    pub(crate) zero_lod: bool,
    pub(crate) quantize: bool,
    pub(crate) round: bool,
}

pub(crate) struct Bindings<'a> {
    pub format: Option<&'a Format>,
    pub key: Key,
    pub units: Option<&'a [Unit]>,
    pub capacity: u32,
    pub forbidden: u32,
    pub unbound_zero: bool,
    pub compute: bool,
}

impl Instruction {
    pub(crate) fn fetch(self) -> bool {
        self.op == Fetch
    }

    fn sampled(self) -> bool {
        matches!(self.op, Tex | Txl | Bias | Gradient)
    }

    // A per-instruction minimum cannot be represented by the TMU sampler
    // state. Such reads and offsets must keep their exact memory format.
    fn supports_tmu(self) -> bool {
        (self.sampled() || self.op == Fetch)
            && self.dimension == TWO_D
            && !self.array
            && !self.shadow
            && self.result == ReturnType::Float
            && !self.offset
            && !self.minimum
    }

    fn memory(self, format: Option<&Format>, key: Key, unbound_zero: bool) -> Action {
        match self.op {
            Size => return Action::Size,
            Levels => return Action::Levels,
            Lod if key.used == 0 => return Action::NoSampler,
            Lod => return Action::Lod,
            _ => {}
        }
        let Some(f) = format else {
            return if unbound_zero && self.texture < SLOTS as u32 {
                Action::Zero
            } else {
                Action::NoTexture
            };
        };
        if f.tmu_only() {
            return Action::NeedsTmu;
        }
        let valid_type = if f.is_integer() {
            self.result == ReturnType::Integer && !self.shadow
        } else {
            self.result == ReturnType::Float
        };
        if !valid_type {
            return Action::BadRead;
        }
        match self.op {
            Fetch => Action::Fetch,
            FetchMs => Action::FetchMs,
            Gather if matches!(self.dimension, ONE_D | THREE_D) => Action::BadGather,
            Gather | Tex | Txl | Bias | Gradient if key.used == 0 => Action::NoSampler,
            Gather | Tex | Txl | Bias | Gradient => Action::Sample,
            _ => Action::BadOperation,
        }
    }

    fn combined_unit(
        self,
        f: &Format,
        key: Key,
        units: &[Unit],
        capacity: u32,
        compute: bool,
    ) -> Option<Plan> {
        if !self.supports_tmu() || f.tmu == UNSUPPORTED {
            return None;
        }
        let wide = f.wide != 0;
        let sampled = self.sampled();
        let sampler = if sampled {
            // V3D cannot filter 32-bit float textures.
            if key.used == 0 || (wide && (key.min_linear != 0 || key.mag_linear != 0)) {
                return None;
            }
            self.sampler as u8
        } else {
            FETCH_SAMPLER
        };
        let limit = if capacity == 0 {
            DRAW_UNITS
        } else {
            capacity as usize
        };
        let unit = units
            .iter()
            .position(|u| u32::from(u.texture) == self.texture && u.sampler == sampler)
            .unwrap_or(units.len());
        if unit == units.len() && unit >= limit {
            return None;
        }
        Some(Plan {
            action: Action::Tmu,
            unit: unit as u8,
            sampler,
            wide,
            // RECT keeps exact pixel coordinates. Normalizing and rescaling
            // loses precision at integral-image boundaries (mps_integral_oracle).
            rect: sampled && key.normalized == 0,
            zero_lod: compute && self.op == Tex,
            quantize: sampled && key.mip == 2,
            round: sampled && key.min_linear != 0 && key.mag_linear != 0,
        })
    }

    pub(crate) fn plan(self, bindings: Bindings<'_>) -> Plan {
        let Bindings {
            format,
            key,
            units,
            capacity,
            forbidden,
            unbound_zero,
            compute,
        } = bindings;
        if let (Some(f), Some(units)) = (format, units)
            && self.texture < SLOTS as u32
            && forbidden & (1 << self.texture) == 0
            && let Some(plan) = self.combined_unit(f, key, units, capacity, compute)
        {
            return plan;
        }
        Plan {
            action: self.memory(format, key, unbound_zero),
            ..Plan::default()
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Usage {
    textures: u32,
    samplers: u32,
    pub(crate) tmu_textures: u32,
    tmu_samplers: u32,
    pairs: [u32; SLOTS],
}

impl Usage {
    // Preserve masks already attached to a restored or translated stage.
    pub(crate) fn include(mut self, textures: u32, samplers: u32) -> Self {
        self.textures |= textures;
        self.samplers |= samplers;
        self
    }
}

pub(crate) fn unsampled(read_mask: u32, tmu_textures: u32) -> u32 {
    read_mask & !tmu_textures
}

// Only compute the general binding masks for stages without a unit table.
pub(crate) fn scan(
    capacity: Option<u32>,
    instructions: impl Iterator<Item = Instruction> + Clone,
) -> Usage {
    let mut usage = Usage::default();
    let mut bad = 0;
    let mut bad_samplers = 0;
    for t in instructions.clone() {
        let slot = (t.texture & 31) as usize;
        let texture = 1 << slot;
        let sampler = 1 << (t.sampler & 31);
        usage.textures |= texture;
        if !matches!(t.op, Fetch | FetchMs | Size | Levels) {
            usage.samplers |= sampler;
        }
        if capacity.is_none() {
            continue;
        }
        if t.sampled() || t.op == Lod {
            usage.tmu_samplers |= sampler;
            if let Some(pair) = usage.pairs.get_mut(slot) {
                *pair |= sampler;
            }
        }
        if t.op != Size && !t.supports_tmu() {
            bad |= texture;
        }
    }
    let Some(capacity) = capacity else {
        return usage;
    };
    usage.tmu_textures = usage.textures & !bad;
    // A sampler shared with any memory-path texture needs its full key.
    for t in instructions.clone() {
        if bad & (1 << (t.texture & 31)) != 0 {
            bad_samplers |= 1 << (t.sampler & 31);
        }
    }
    usage.tmu_samplers &= !bad_samplers;
    // A unit shortage can force a later instruction to use the memory
    // path. In that case preserve all formats and sampler keys.
    let mut pairs = [0; DRAW_UNITS + 1];
    let mut count = 0;
    for t in instructions {
        if count > DRAW_UNITS || usage.tmu_textures & (1 << (t.texture & 31)) == 0 || t.op == Size {
            continue;
        }
        let pair = (t.texture << 8)
            | if t.op == Fetch {
                u32::from(FETCH_SAMPLER)
            } else {
                t.sampler
            };
        if !pairs[..count].contains(&pair) {
            pairs[count] = pair;
            count += 1;
        }
    }
    if count > capacity as usize {
        usage.tmu_textures = 0;
        usage.tmu_samplers = 0;
    }
    usage
}

impl Key {
    // When both clamps select the same mip, round in texels at that level.
    // With a linear blend only an integral, pinned LOD forces one level.
    fn pinned_level(self) -> Option<u32> {
        let high = self.max_lod().max(0.0);
        let low = self.min_lod().max(0.0).min(high);
        if self.mip == 1 {
            let nearest = |lod: f32| (lod - 0.5).ceil().max(0.0) as u32;
            let first = nearest(low);
            (first == nearest(high)).then_some(first)
        } else {
            (low == high && high == high.floor()).then_some(low as u32)
        }
    }
}

impl<'a> Builder<'a> {
    pub(crate) fn tmu_lod(self, key: Key, lod: Def<'a>) -> Def<'a> {
        let b = self;
        let clamped = b.clamp_lod(key, lod);
        b.fmul_imm(b.ffloor(b.fmul_imm(clamped, 64.0)), 1.0 / 64.0)
    }

    fn level_size(self, key: Key, size: Def<'a>, lod: Option<Def<'a>>) -> Def<'a> {
        let b = self;
        if key.mip == 0 {
            return size;
        }
        if let Some(lod) = lod {
            let mut lod = b.fmax(b.clamp_lod(key, lod), b.imm_float(0.0));
            // Nearest samples at the rounded level. Linear blends use the finer level.
            if key.mip == 1 {
                lod = b.fadd_imm(lod, 0.5);
            }
            let shift = b.imin(b.f2i32(b.ffloor(lod)), b.imm_int(15));
            b.imax(b.ishr(size, shift), b.imm_int(1))
        } else if let Some(shift) = key.pinned_level().filter(|&s| s > 0) {
            b.imax(b.ishr_imm(size, shift.min(15)), b.imm_int(1))
        } else {
            size
        }
    }

    // V3D truncates linear weights to eight fractional bits. Add half a
    // step in level texels for nearest rounding and preserve extra channels.
    pub(crate) fn tmu_coord(
        self,
        key: Key,
        coord: Def<'a>,
        count: u8,
        size: Option<Def<'a>>,
        lod: Option<Def<'a>>,
    ) -> Def<'a> {
        let b = self;
        let bias = if let Some(size) = size {
            let level = b.level_size(key, size, lod);
            b.frcp(b.fmul_imm(b.i2f32(b.trim(level, 2)), 512.0))
        } else {
            b.imm_float(1.0 / 512.0)
        };
        let xy = b.fadd(b.trim(coord, 2), bias);
        let x = b.channel(xy, 0);
        let y = b.channel(xy, 1);
        match count {
            2 => b.vec2(x, y),
            3 => b.vec3(x, y, b.channel(coord, 2)),
            4 => b.vec4(x, y, b.channel(coord, 2), b.channel(coord, 3)),
            _ => unreachable!("texture coordinates must have two to four components"),
        }
    }
}

const _: () = {
    assert!(size_of::<SampleInfo>() == 12 && align_of::<SampleInfo>() == 4);
    assert!(offset_of!(SampleInfo, opcode) == 0 && offset_of!(SampleInfo, dimension) == 4);
    assert!(offset_of!(SampleInfo, array) == 8 && offset_of!(SampleInfo, shadow) == 9);
    assert!(size_of::<SampleSources>() == 48 && align_of::<SampleSources>() == 8);
    assert!(offset_of!(SampleSources, offset) == 0 && offset_of!(SampleSources, comparison) == 8);
    assert!(offset_of!(SampleSources, lod) == 16 && offset_of!(SampleSources, bias) == 24);
    assert!(
        offset_of!(SampleSources, minimum) == 32
            && offset_of!(SampleSources, coord_components) == 40
    );
    assert!(
        offset_of!(SampleSources, component) == 41
            && offset_of!(SampleSources, offset_channels) == 42
    );
    assert!(offset_of!(SampleSources, fragment) == 43);
    assert!(size_of::<TextureFields>() == 28 && align_of::<TextureFields>() == 4);
    assert!(offset_of!(TextureFields, texture) == 0 && offset_of!(TextureFields, sampler) == 4);
    assert!(offset_of!(TextureFields, result) == 8 && offset_of!(TextureFields, sample) == 12);
    assert!(offset_of!(TextureFields, offset) == 24 && offset_of!(TextureFields, minimum) == 25);
    assert!(size_of::<Unit>() == 2 && align_of::<Unit>() == 1);
    assert!(offset_of!(Unit, texture) == 0 && offset_of!(Unit, sampler) == 1);
    assert!(size_of::<Usage>() == 80 && align_of::<Usage>() == 4);
    assert!(offset_of!(Usage, textures) == 0 && offset_of!(Usage, samplers) == 4);
    assert!(offset_of!(Usage, tmu_textures) == 8 && offset_of!(Usage, tmu_samplers) == 12);
    assert!(offset_of!(Usage, pairs) == 16);
};

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Fetches {
    base: u32,
    other: u32,
}

#[repr(C)]
pub(crate) struct View {
    handle: u32,
    width: u32,
    height: u32,
    kind: u32,
    layers: u32,
    levels: u32,
}

impl Fetches {
    // A dynamic or sampled use prevents a base-only copy for the entire
    // compiled variant, independent of instruction order.
    pub(crate) fn record(mut self, slot: u32, constant_zero: bool) -> Self {
        if constant_zero {
            self.base |= 1 << slot;
        } else {
            self.other |= 1 << slot;
        }
        self
    }

    pub(crate) fn base_copy(
        &self,
        slot: u32,
        view: View,
        textures: &[u32; SLOTS],
        buffers: &[u32; 31],
    ) -> bool {
        let bit = 1 << slot;
        // A shared handle may need a full copy through another active view.
        self.base & !self.other & bit != 0
            && view.kind == 0
            && view.layers <= 1
            && (2..=15).contains(&view.levels)
            && view.handle != 0
            && !textures
                .iter()
                .enumerate()
                .any(|(i, &h)| i != slot as usize && h == view.handle)
            && !buffers.contains(&view.handle)
    }
}

impl From<&crate::pass::Texture> for View {
    fn from(texture: &crate::pass::Texture) -> Self {
        Self {
            handle: texture.handle,
            width: texture.width,
            height: texture.height,
            kind: texture.kind.into(),
            layers: texture.layers,
            levels: texture.levels,
        }
    }
}

impl View {
    // Estimate when a tiled copy for a single-level image would cost more
    // than the work itself. The divisor allows for repeated four-tap reads.
    pub(crate) fn raster(
        self,
        groups: &[u32; 3],
        local: &[u32; 3],
        threads: Option<&[u32; 3]>,
    ) -> bool {
        let pixels = u64::from(self.width) * u64::from(self.height);
        if self.kind != 0 || self.layers > 1 || self.levels > 1 || pixels < 1 << 20 {
            return false;
        }
        let [x, y, z] = match threads {
            Some(grid) => grid.map(u64::from),
            None => core::array::from_fn(|i| u64::from(groups[i]) * u64::from(local[i])),
        };
        z == 1 && x != 0 && y != 0 && x <= pixels / 16 / y
    }
}

const _: () = {
    assert!(size_of::<Fetches>() == 8 && align_of::<Fetches>() == 4);
    assert!(offset_of!(Fetches, base) == 0 && offset_of!(Fetches, other) == 4);
    assert!(size_of::<View>() == 24 && align_of::<View>() == 4);
    assert!(offset_of!(View, handle) == 0 && offset_of!(View, width) == 4);
    assert!(offset_of!(View, height) == 8 && offset_of!(View, kind) == 12);
    assert!(offset_of!(View, layers) == 16 && offset_of!(View, levels) == 20);
};

pub(crate) struct Sources<'a> {
    pub builder: Builder<'a>,
    pub coord: Option<Def<'a>>,
    pub lod: Option<Def<'a>>,
    pub ms_index: Option<Def<'a>>,
    pub components: u8,
}

impl Instruction {
    // Queries bypass sampling conversions. Only a completed memory read
    // needs channel selection before Mesa resizes the destination vector.
    pub(crate) fn lower<'a>(
        self,
        bindings: Bindings<'_>,
        source: Sources<'a>,
        sample: impl FnOnce(Def<'a>) -> Def<'a>,
        shape: impl FnOnce(Def<'a>) -> (u8, u8),
    ) -> (Plan, Option<Def<'a>>) {
        let plan = self.plan(bindings);
        let Sources {
            builder,
            coord,
            lod,
            ms_index,
            components,
        } = source;
        let coordinate = || coord.expect("Mesa texture read without a coordinate");
        let value = match plan.action {
            Action::Size => builder.dimensions(lod, self.dimension, self.array, components),
            Action::Levels => builder.levels(),
            Action::Lod => sample(coordinate()),
            Action::Fetch | Action::FetchMs | Action::Sample => {
                let value = match plan.action {
                    Action::Fetch => builder.read(coordinate(), lod, self.dimension, self.array),
                    Action::FetchMs => builder.read_ms(coordinate(), ms_index),
                    _ => sample(coordinate()),
                };
                let (components, bits) = shape(value);
                self.memory_result(builder, value, components, bits)
            }
            _ => return (plan, None),
        };
        (plan, Some(value))
    }

    // A shadow gather has a vector result. Only a scalar comparison
    // bypasses the texture's channel mapping.
    fn memory_result<'a>(
        self,
        builder: Builder<'a>,
        value: Def<'a>,
        components: u8,
        bits: u8,
    ) -> Def<'a> {
        if self.shadow && self.op != Gather {
            builder.channel(value, 0)
        } else if builder.swizzle != 0 && bits == 32 {
            builder.read_swizzle(value, components)
        } else {
            value
        }
    }
}

pub(crate) enum Store {
    Render,
    Deferred,
    Missing,
    Mismatch,
    Direct,
    Integer,
    Float,
}

pub(crate) fn store(
    render: bool,
    subpass: bool,
    format: Option<&Format>,
    integer: bool,
    bits: u8,
) -> Store {
    if render {
        return Store::Render;
    }
    if subpass {
        // The imageblock flush runs after workgroup coarsening.
        return Store::Deferred;
    }
    let Some(format) = format else {
        return Store::Missing;
    };
    if format.is_integer() != integer {
        Store::Mismatch
    } else if bits == 32 {
        Store::Direct
    } else if integer {
        Store::Integer
    } else {
        Store::Float
    }
}
