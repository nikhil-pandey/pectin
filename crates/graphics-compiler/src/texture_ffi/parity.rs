//! Build sparse native descriptor tables for the original compute key
//! workload. Only selected fields and the inline prefix are initialized.
use super::{bound_sampler, bound_texture, inline_key, inline_samplers};
use crate::compiler::variant::{Dispatch, KeyStatus};
use crate::pass::Texture;
use crate::texture::{INLINE, Key, SLOTS, Sampler, StageKey};
use core::mem::MaybeUninit;

pub(crate) use pectin_graphics_layout::image::decode_half as half;

pub(crate) fn inline(bits: u64) -> Key {
    inline_key(bits, half)
}

pub(crate) fn compute(
    dispatch: Dispatch<'_>,
    bindings: &[Option<(Texture, u8)>; SLOTS],
    arguments: &[Option<Sampler>; SLOTS],
    count: u32,
    bits: &[u64; INLINE],
    stage: StageKey<'_>,
) -> KeyStatus {
    let usage = dispatch.usage;
    let active = usage.tex_read_mask | usage.tex_write_mask | usage.tex_query_mask;
    let mut textures = [MaybeUninit::<Texture>::uninit(); SLOTS];
    let mut samplers = [MaybeUninit::<Sampler>::uninit(); SLOTS];
    let mut dimensions = [MaybeUninit::uninit(); SLOTS];
    let mut words = [MaybeUninit::uninit(); INLINE];
    for (word, &value) in words.iter_mut().zip(bits).take(count as usize) {
        word.write(value);
    }
    for slot in 0..SLOTS {
        if active & (1 << slot) != 0 {
            if let Some((texture, dimension)) = bindings[slot] {
                textures[slot].write(texture);
                dimensions[slot].write(dimension);
            } else {
                // SAFETY: Write only the handle field in the slot's own
                // aligned storage. No descriptor reference is formed.
                unsafe { (&raw mut (*textures[slot].as_mut_ptr()).handle).write(0) };
            }
        }
        if usage.smp_mask & (1 << slot) != 0 {
            if let Some(sampler) = arguments[slot] {
                samplers[slot].write(sampler);
            } else {
                // SAFETY: Initialize only this selected slot's validity byte.
                unsafe { (&raw mut (*samplers[slot].as_mut_ptr()).valid).write(0) };
            }
        }
    }
    // SAFETY: Exactly min(count, INLINE) consecutive words are live.
    let inline = unsafe { inline_samplers(&words, count, half) };
    stage.compute(
        dispatch,
        |slot| {
            assert_ne!(active & (1 << slot), 0);
            // SAFETY: Every selected texture has a handle. Only bound
            // descriptors have a live dimension and complete contents.
            unsafe { bound_texture(&textures[slot], &dimensions[slot]) }
        },
        |slot| {
            assert_ne!(usage.smp_mask & (1 << slot), 0);
            // SAFETY: All selected validity flags and valid samplers are live.
            unsafe { bound_sampler(&samplers[slot]) }
        },
        inline,
    )
}
