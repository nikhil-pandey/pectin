//! Texture and sampler state baked into each stage of a render variant.

use crate::pass::{BindingStatus, Texture};
use crate::schedule::{Action, Variant};
use crate::specialization;
use crate::texture::{self, INLINE, Key, SLOTS, Sampler, StageKey};
use core::mem::offset_of;

// Vertex resources require exact bindings. Only the TMU classes of the
// fragment resources are predictable before the first draw.
pub(crate) fn predictable(
    vertex_textures: u32,
    vertex_samplers: u32,
    fragment_textures: u32,
    fragment_samplers: u32,
    tmu_textures: u32,
    tmu_samplers: u32,
) -> bool {
    vertex_textures == 0
        && vertex_samplers == 0
        && fragment_textures & !tmu_textures == 0
        && fragment_samplers & !tmu_samplers == 0
}

pub(crate) fn predict_bindings(mask: u32, textures: &mut [Texture; SLOTS]) {
    for (slot, texture) in textures.iter_mut().enumerate() {
        if mask & (1 << slot) != 0 {
            texture.predict();
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct StageStatus {
    pub(crate) status: BindingStatus,
    pub(crate) slot: u8,
    pub(crate) expected: u8,
    pub(crate) fragment: bool,
}

const _: () = {
    assert!(size_of::<StageStatus>() == 4 && align_of::<StageStatus>() == 1);
    assert!(offset_of!(StageStatus, status) == 0);
    assert!(offset_of!(StageStatus, slot) == 1);
    assert!(offset_of!(StageStatus, expected) == 2 && offset_of!(StageStatus, fragment) == 3);
};

impl StageKey<'_> {
    pub(crate) fn prepare<'a>(
        self,
        texture_mask: u32,
        sampler_mask: u32,
        mut texture: impl FnMut(usize) -> Option<(&'a Texture, u8)>,
        mut sampler: impl FnMut(usize) -> Sampler,
        inline: impl Iterator<Item = Key>,
    ) -> StageStatus {
        for slot in 0..SLOTS {
            if texture_mask & (1 << slot) == 0 {
                continue;
            }
            // Unbound render textures read as zero.
            let Some((bound, dimension)) = texture(slot) else {
                continue;
            };
            let key = bound.key(dimension, true, true, false);
            if !matches!(key.status, BindingStatus::Ready) {
                return StageStatus {
                    status: key.status,
                    slot: slot as u8,
                    expected: key.expected,
                    fragment: false,
                };
            }
            self.formats[slot] = key.format;
            self.swizzles[slot] = key.swizzle;
        }
        for (slot, key) in self.samplers[..SLOTS].iter_mut().enumerate() {
            if sampler_mask & (1 << slot) != 0 {
                *key = Key::bound(sampler(slot));
            }
        }
        for (key, decoded) in self.samplers[SLOTS..].iter_mut().zip(inline) {
            *key = decoded;
        }
        StageStatus::default()
    }
}

#[repr(C)]
pub(crate) struct KeyState {
    pub(crate) raster_mask: u32,
    pub(crate) tmu_textures: u32,
    pub(crate) tmu_samplers: u32,
    pub(crate) layer_prim: u8,
    pub(crate) points: u8,
    pub(crate) prediction: bool,
}

pub(crate) type Samplers = [Key; SLOTS + INLINE];

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Bindings {
    pub(crate) formats: [u8; SLOTS],
    pub(crate) swizzles: [u32; SLOTS],
    pub(crate) samplers: Samplers,
}

impl Bindings {
    fn stage(&mut self) -> StageKey<'_> {
        StageKey {
            formats: &mut self.formats,
            swizzles: &mut self.swizzles,
            samplers: &mut self.samplers,
        }
    }
}

// Lookup compares every byte. Name the reserved bytes so that whole-record
// copies preserve their zero values and the original variant key format.
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct VariantKey {
    layer_prim: u8,
    points: u8,
    pub(crate) stencil_step: u8,
    reserved: u8,
    pub(crate) raster_mask: u32,
    pub(crate) vertex: Bindings,
    pub(crate) fragment: Bindings,
    pub(crate) config_size: u8,
    pub(crate) config: specialization::Config,
    pub(crate) values: specialization::Key,
    tail: [u8; 3],
}

impl VariantKey {
    pub(crate) fn specialize_fragment(
        &self,
        cacheable: bool,
        apply: impl FnMut(specialization::Step) -> bool,
    ) {
        specialization::fragment(cacheable, self.config_size, &self.values, apply);
    }

    pub(crate) fn new(raster_mask: u32, fragment_textures: u32) -> Self {
        Self {
            layer_prim: 0,
            points: 0,
            stencil_step: 0,
            reserved: 0,
            raster_mask: raster_mask & fragment_textures,
            vertex: Bindings::default(),
            fragment: Bindings::default(),
            config_size: 0,
            config: [0; 64],
            values: specialization::Key::default(),
            tail: [0; 3],
        }
    }

    pub(crate) fn prepare(
        &mut self,
        state: KeyState,
        texture_samplers: &[u32; SLOTS],
        mut bind: impl FnMut(usize, StageKey<'_>) -> StageStatus,
        save_samplers: impl FnOnce(&Samplers),
    ) -> StageStatus {
        let mut result = bind(0, self.vertex.stage());
        if matches!(result.status, BindingStatus::Ready) {
            result = bind(1, self.fragment.stage());
            result.fragment = true;
        }
        let ready = matches!(result.status, BindingStatus::Ready);
        // Background prediction records the primitive even for a rejected key.
        if ready || state.prediction {
            self.layer_prim = state.layer_prim;
            self.points = state.points;
        }
        if ready {
            // The hardware needs every sampler field. Only argument samplers
            // are eligible for simplification in the shader variant.
            save_samplers(&self.fragment.samplers);
            let (arguments, _) = self.fragment.samplers.as_chunks_mut::<SLOTS>();
            texture::canonicalize(
                &mut self.fragment.formats,
                &mut self.fragment.swizzles,
                &mut arguments[0],
                state.tmu_textures,
                state.tmu_samplers,
                texture_samplers,
                self.raster_mask,
            );
        }
        result
    }

    pub(crate) fn configure(&mut self, size: u8, stencil: u8, mut byte: impl FnMut(usize) -> u8) {
        self.config_size = size.min(self.config.len() as u8);
        for (i, dst) in self.config[..usize::from(self.config_size)]
            .iter_mut()
            .enumerate()
        {
            *dst = byte(i);
        }
        self.stencil_step = stencil;
    }

    // The list is newest first. A pending or failed match still owns its key.
    pub(crate) fn find<'a, T>(&self, mut keys: impl Iterator<Item = (T, &'a Self)>) -> Option<T> {
        keys.find_map(|(entry, key)| (key == self).then_some(entry))
    }

    pub(crate) fn vertex(&self) -> (&Bindings, u8, u8) {
        (&self.vertex, self.layer_prim, self.points)
    }

    pub(crate) fn specialize(
        &mut self,
        fields: &specialization::Fields,
        count: u32,
        mut copy: impl FnMut(usize, usize, &mut [u8]) -> bool,
    ) -> bool {
        specialization::pack(fields, count, &mut self.values, |_, field| {
            field.read(&mut copy)
        })
    }

    // A specialized draw never waits. Only a missing key can accrue demand.
    pub(crate) fn values_action(
        &self,
        state: Variant,
        ok: bool,
        wanted: &mut [specialization::Wanted; 8],
        versions: &mut u32,
    ) -> Action {
        match state {
            Variant::Done if ok => Action::Ready,
            Variant::Missing if specialization::want(wanted, versions, &self.values) => {
                Action::Queue
            }
            _ => Action::Ignore,
        }
    }
}

const _: () = {
    assert!(size_of::<KeyState>() == 16 && align_of::<KeyState>() == 4);
    assert!(offset_of!(KeyState, raster_mask) == 0 && offset_of!(KeyState, tmu_textures) == 4);
    assert!(offset_of!(KeyState, tmu_samplers) == 8 && offset_of!(KeyState, layer_prim) == 12);
    assert!(offset_of!(KeyState, points) == 13 && offset_of!(KeyState, prediction) == 14);
    assert!(size_of::<Bindings>() == 464 && align_of::<Bindings>() == 4);
    assert!(offset_of!(Bindings, formats) == 0 && offset_of!(Bindings, swizzles) == 16);
    assert!(offset_of!(Bindings, samplers) == 80);
    assert!(size_of::<VariantKey>() == 1036 && align_of::<VariantKey>() == 4);
    assert!(offset_of!(VariantKey, layer_prim) == 0 && offset_of!(VariantKey, points) == 1);
    assert!(offset_of!(VariantKey, stencil_step) == 2 && offset_of!(VariantKey, raster_mask) == 4);
    assert!(offset_of!(VariantKey, vertex) == 8 && offset_of!(VariantKey, fragment) == 472);
    assert!(offset_of!(VariantKey, config_size) == 936 && offset_of!(VariantKey, config) == 937);
    assert!(offset_of!(VariantKey, values) == 1001 && offset_of!(VariantKey, tail) == 1033);
};
