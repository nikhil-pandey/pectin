//! The compiler and Metal share one damage table under the same unfair lock.
#![allow(
    unsafe_code,
    reason = "The Metal and compiler entries share a locked table and read strided vertices"
)]

#[cfg(any(test, target_vendor = "apple"))]
use crate::damage::{Damage, Rectangles};
use crate::geometry::Rect;
#[cfg(any(test, target_vendor = "apple"))]
use crate::geometry::{self, Point};

#[cfg(test)]
mod tests;

/// # Safety
/// If coverage is needed, supply count readable int[4] entries disjoint
/// from out. A declined request can have a null damage pointer.
pub(crate) unsafe fn copy_scanout(rects: *const Rect, count: i32, out: &mut [Rect]) -> bool {
    if count <= 0 || out.len() != count as usize || rects.is_null() || !rects.is_aligned() {
        return false;
    }
    // SAFETY: The scanout caller supplies this many initialized int[4] entries
    // once an operation needs coverage. drawing.h verifies the layout.
    // Copy before a callback can modify the job or the client storage.
    let rects = unsafe { core::slice::from_raw_parts(rects, out.len()) };
    out.copy_from_slice(rects);
    true
}

#[cfg(not(test))]
mod output {
    use crate::damage::Damage;
    use core::ffi::c_void;

    // The renderer retains this immutable descriptor for the life of the
    // process. mfcs_pass.h checks mfrp_damage at the Objective-C boundary.
    #[repr(C)]
    pub struct DamageSink {
        table: *mut Damage,
        lock: *mut c_void,
        acquire: unsafe extern "C" fn(*mut c_void),
        release: unsafe extern "C" fn(*mut c_void),
    }

    const _: () = {
        use core::mem::offset_of;
        assert!(size_of::<DamageSink>() == 32 && align_of::<DamageSink>() == 8);
        assert!(offset_of!(DamageSink, table) == 0 && offset_of!(DamageSink, lock) == 8);
        assert!(offset_of!(DamageSink, acquire) == 16 && offset_of!(DamageSink, release) == 24);
    };

    // SAFETY: The pointers never change. Every table access acquires the
    // lock in this descriptor and releases it on the acquiring thread.
    unsafe impl Sync for DamageSink {}

    impl DamageSink {
        /// # Safety
        /// Supply a live mfrp_damage descriptor. Its lock must exclusively
        /// protect the initialized table. Enter without holding that lock.
        unsafe fn update<T>(&self, apply: impl FnOnce(&mut Damage) -> T) -> T {
            // SAFETY: The descriptor retains both allocations. The closure
            // cannot return the temporary exclusive reference to the table.
            unsafe {
                (self.acquire)(self.lock);
                let result = apply(&mut *self.table);
                (self.release)(self.lock);
                result
            }
        }

        /// Record a store while submitting or retiring a render pass.
        ///
        /// # Safety
        /// Keep the process-lifetime descriptor and its lock and table
        /// live. Hold the compiler mutex and enter without the damage lock.
        pub unsafe fn region(&self, id: u32, size: [u32; 2], bounds: [u32; 4]) {
            // SAFETY: The compiler retains the descriptor and the locked
            // callback only writes this surface's damage.
            unsafe { self.update(|table| table.region(id, size, bounds)) };
        }
    }

    #[cfg(target_vendor = "apple")]
    mod metal {
        use super::super::{Rect, Rectangles, Vertices, draw};
        use super::{Damage, DamageSink, c_void};

        static mut DAMAGE_LOCK: crate::locks::StreamLock = crate::locks::STREAM_LOCK;

        // SAFETY: The checked os_unfair_lock stays stationary until exit.
        // Only the platform functions read or change its opaque word.
        unsafe extern "C" {
            fn os_unfair_lock_lock(lock: *mut c_void);
            fn os_unfair_lock_unlock(lock: *mut c_void);
        }

        // SAFETY: Every field is an integer or bool. Zero is the original
        // invalid-surface state. Only the locked update borrows the table.
        static mut TABLE: Damage = unsafe { core::mem::zeroed() };

        // SAFETY: The sole descriptor for Metal's display.h entries and
        // render-pass stores retains both static allocations until exit.
        #[unsafe(no_mangle)]
        static pectin_output_damage: DamageSink = DamageSink {
            table: &raw mut TABLE,
            lock: (&raw mut DAMAGE_LOCK).cast(),
            acquire: os_unfair_lock_lock,
            release: os_unfair_lock_unlock,
        };

        // SAFETY: Unique display.h entry. The caller holds no damage lock.
        #[unsafe(no_mangle)]
        unsafe extern "C" fn rv_sd_break(id: u32) {
            // SAFETY: The shared descriptor and its lock stay live.
            unsafe { pectin_output_damage.update(|table| table.invalidate(id)) };
        }

        /// # Safety
        /// Supply count stable vertices with stride measured in floats and
        /// optionally count validity bytes. Valid XY pairs must be aligned
        /// and readable in one allocation. Enter without the damage lock.
        // SAFETY: The signature matches the Metal draw in display.h.
        #[unsafe(no_mangle)]
        unsafe extern "C" fn rv_sd_draw(
            id: u32,
            width: u32,
            height: u32,
            xy: *const f32,
            stride: u32,
            valid: *const u8,
            count: usize,
            strip: i32,
            x0: i32,
            y0: i32,
            x1: i32,
            y1: i32,
        ) {
            let vertices = Vertices {
                xy,
                stride,
                valid,
                count,
                strip: strip != 0,
            };
            // SAFETY: The Metal caller retains all input storage independently
            // of the table for this synchronous update.
            unsafe {
                pectin_output_damage.update(|table| {
                    draw(
                        table,
                        id,
                        [width, height],
                        Rect { x0, y0, x1, y1 },
                        vertices,
                    )
                })
            }
        }

        /// # Safety
        /// Enter without the damage lock. For a trackable surface, supply
        /// separate writable space for 96 int[4] rectangles.
        // SAFETY: Only the returned prefix is initialized, as in display.h.
        #[unsafe(no_mangle)]
        unsafe extern "C" fn rv_sd_take(
            id: u32,
            width: u32,
            height: u32,
            seed: u32,
            fresh: i32,
            out: *mut Rectangles,
        ) -> i32 {
            if !crate::damage::trackable(id, width, height) {
                return -1;
            }
            // SAFETY: The caller exclusively owns the output. A conversion
            // consumes the previous damage before releasing the same lock.
            unsafe {
                pectin_output_damage
                    .update(|table| table.take(id, [width, height], seed, fresh != 0, &mut *out))
            }
        }
    }
}

#[cfg(not(test))]
pub use output::DamageSink;

#[cfg(any(test, target_vendor = "apple"))]
struct Vertices {
    xy: *const f32,
    stride: u32,
    valid: *const u8,
    count: usize,
    strip: bool,
}

#[cfg(any(test, target_vendor = "apple"))]
/// # Safety
/// Keep the optional validity bytes and the aligned XY pairs of every valid
/// vertex readable through the draw. Each stride counts floats.
unsafe fn draw(table: &mut Damage, id: u32, size: [u32; 2], clip: Rect, vertices: Vertices) {
    let Vertices {
        xy,
        stride,
        valid,
        count,
        strip,
    } = vertices;
    // Delay every read until a matching record exists. Rejected vertices in
    // device.m can have uninitialized positions.
    let allowed = |i: usize| {
        // SAFETY: geometry::triangles only yields indices below count.
        valid.is_null() || unsafe { valid.add(i).read() != 0 }
    };
    let triangles = geometry::triangles(count, strip).filter_map(|indices| {
        if !indices.into_iter().all(allowed) {
            return None;
        }
        Some(indices.into_iter().map(|i| {
            // SAFETY: Valid vertices have an initialized XY pair at this stride.
            unsafe { xy.add(i * stride as usize).cast::<Point>().read() }
        }))
    });
    table.draw(id, size, clip, triangles);
}
