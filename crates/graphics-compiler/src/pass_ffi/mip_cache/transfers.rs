//! Render and compute views of the same raster allocation. Check every TFU
//! source address, including copies deferred by a pinned or aborted reader.
use super::{Cache, Fixture, Pass, RGBA8_UNORM, Surface, Texture, acquisition};
use crate::shadow_ffi::{Compute, Output, storage::Mip};
use core::ptr;
use pectin_graphics_layout::transfer::{Buffer, raster_surface};

// SAFETY: compiler_abi.c uses the same native store projection as render
// completion. The returned root pointer is borrowed only during store_mip.
unsafe extern "C" {
    fn pectin_mip_store(surface: &Surface, texture: &Texture, generation: u64) -> Mip;
}

struct View<'a> {
    slot: Compute,
    cache: Cache<'a>,
}

impl View<'_> {
    fn state(&self) -> (u32, bool, u32) {
        // SAFETY: This compute reference still holds its pin even when a
        // store evicted the entry. The borrow ends before the next mutation.
        unsafe { self.slot.entry.as_ref() }
            .expect("pinned entry")
            .state()
    }
}

impl Drop for View<'_> {
    fn drop(&mut self) {
        let output = Output::slot(&mut self.slot, &mut []);
        // SAFETY: This single slot owns exactly one completed acquisition.
        unsafe { self.cache.release(output.compute_hold(0), true) };
    }
}

struct Chain {
    source: *mut Buffer,
    texture: Texture,
}

impl Chain {
    fn write(&mut self, cache: Cache<'_>, level: usize) {
        let texture = &mut self.texture;
        let surface = raster_surface(
            self.source,
            texture.level_offset[level],
            texture.width >> level,
            texture.height >> level,
            texture.level_pitch[level],
            RGBA8_UNORM,
        );
        // SAFETY: The source allocation and root descriptor stay live and
        // immutable through this locked store. Publish the generation last.
        unsafe { cache.store_mip(pectin_mip_store(&surface, texture, texture.generation + 1)) };
        texture.generation += 1;
    }

    fn sample(&self, fixture: &Fixture<'_>) -> Pass {
        let pass = Pass::new();
        fixture.shadow(&pass, &self.texture, RGBA8_UNORM, &mut [0; 256]);
        pass
    }

    fn copies(&self, fixture: &Fixture<'_>, mask: u32) {
        let pass = self.sample(fixture);
        let device = fixture.device;
        let mut first = device.tfu_count();
        pass.copy(&mut [0; 256]);
        for level in 0..self.texture.levels as usize {
            if mask & (1 << level) != 0 {
                assert!(first < device.tfu_count());
                assert_eq!(
                    device.tfu(first).0,
                    self.texture.va + self.texture.level_offset[level]
                );
                first += 1;
            }
        }
        assert_eq!(first, device.tfu_count());
        fixture.release(pass);
    }
}

impl Fixture<'_> {
    fn compute(&self, texture: &Texture) -> View<'_> {
        let mut slot = Compute::default();
        let mut error = [0; 128];
        let output = Output::slot(&mut slot, &mut error);
        // The compute path uses its own stack-local source wrapper and
        // explicit output. Only render requests borrow a pass context.
        let job = acquisition::Job {
            context: ptr::null_mut(),
            ops: self.globals.shadow,
        };
        // SAFETY: This dispatch has one writable slot and the locked cache
        // is exclusively available until the transfer returns.
        let destination = unsafe { job.compute(texture, RGBA8_UNORM, 0, &output) };
        assert!(!destination.is_null());
        View {
            slot,
            cache: self.cache(),
        }
    }

    pub(super) fn transfers(&self, source: *mut Buffer, (handle, va): (u32, u32)) {
        let cache = self.cache();
        let mut texture = Texture {
            handle,
            va,
            width: 64,
            height: 32,
            pitch: 256,
            pixel_format: 70,
            generation: 1,
            levels: 3,
            ..Texture::default()
        };
        texture.level_offset[..3].copy_from_slice(&[0, 8192, 10240]);
        texture.level_pitch[..3].copy_from_slice(&[256, 128, 64]);
        let mut chain = Chain { source, texture };

        // A store through a second import evicts the first view while the
        // compute reader still holds its original reference.
        let imported = Texture {
            levels: 1,
            surface_id: 7,
            ..texture
        };
        let pinned = self.compute(&imported);
        assert_eq!(pinned.state().0, 7);
        cache.invalidate(999, 6);
        assert_eq!(cache.count(), 1);
        assert!(!pinned.state().1);
        cache.invalidate(999, 7);
        assert_eq!(cache.count(), 0);
        let (_, evicted, pins) = pinned.state();
        assert!(evicted && pins == 1);
        drop(pinned);
        chain.copies(self, 7);
        chain.copies(self, 0);

        // A base-only sampler reuses the full allocation and leaves the
        // other levels dirty for a later mipmapped read.
        let first = cache.first();
        let mut base = Texture {
            levels: 1,
            ..texture
        };
        let initial = self.device.tfu_count();
        let view = self.compute(&base);
        assert_eq!(self.device.tfu_count(), initial);
        assert_eq!(cache.count(), 1);
        let dst = view.slot.destination;
        assert_eq!(
            (dst.levels, dst.bo, dst.offset),
            (1, first.bo, first.offset)
        );
        drop(view);
        chain.write(cache, 2);
        base.generation = chain.texture.generation;
        let one = Pass::new();
        let mut message = [0; 128];
        let rt = self.shadow(&one, &base, RGBA8_UNORM, &mut message);
        assert_eq!((rt.levels, rt.bo, rt.offset), (1, first.bo, first.offset));
        one.copy(&mut message);
        assert_eq!(self.device.tfu_count(), initial);
        self.release(one);
        chain.copies(self, 4);
        chain.write(cache, 0);
        chain.write(cache, 1);
        base.generation = chain.texture.generation;
        let view = self.compute(&base);
        let dst = view.slot.destination;
        assert_eq!((dst.bo, dst.levels), (first.bo, 1));
        assert_eq!(self.device.tfu_count(), initial + 2);
        assert_eq!(self.device.tfu(initial + 1).0, va);
        drop(view);
        chain.copies(self, 2);
        chain.write(cache, 1);
        chain.copies(self, 2);
        chain.write(cache, 0);
        chain.write(cache, 2);
        chain.copies(self, 5);

        let old = cache.first().bo;
        chain.write(cache, 1);
        let start = self.device.tfu_count();
        let cs = self.compute(&chain.texture);
        assert_eq!(cs.slot.destination.bo, old);
        assert_eq!(self.device.tfu_count(), start + 1);
        assert_eq!(self.device.tfu(start).0, va + chain.texture.level_offset[1]);
        drop(cs);
        chain.copies(self, 0);

        chain.texture.generation += 1; // unrelated write before a known mip store
        chain.write(cache, 2);
        chain.copies(self, 7);
        chain.texture.level_offset[2] += 256;
        chain.write(cache, 1);
        chain.copies(self, 7);
        chain.write(cache, 0);
        self.release(chain.sample(self)); // abort before any copies
        chain.copies(self, 7);
        let reader = chain.sample(self);
        chain.write(cache, 1);
        chain.copies(self, 7); // the pinned copy must not be modified
        self.release(reader);
        cache.clear();
    }
}
