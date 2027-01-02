//! Offline draws use live GPU allocations, including for the invalid mip
//! descriptors. Only the backend is simulated.
use super::{entry_ffi, v3d};
use crate::batch::SurfaceRef;
use crate::drawing_ffi::{ClientDraw, Source, submit, submit_clear};
use core::ffi::{CStr, c_void};
use core::ptr::{from_ref, null_mut};
use std::println;

pub(super) struct Gpu {
    pub(super) device: *mut c_void,
    backend: *mut c_void,
    pub(super) connection: Option<u32>,
}

pub(super) struct Image {
    pub(super) surface: Source,
    pub(super) buffer: *mut c_void,
}

impl Gpu {
    /// # Safety
    /// Borrow the standalone allocation device and its offline log. Use this
    /// client on the only submitting thread until all comparisons finish.
    pub(super) unsafe fn new(device: *mut c_void, backend: *mut c_void) -> Self {
        Self {
            device,
            backend,
            connection: None,
        }
    }

    /// # Safety
    /// Borrow the process device on the supplied live hardware connection.
    pub(super) unsafe fn hardware(device: *mut c_void, connection: u32) -> Self {
        Self {
            device,
            backend: null_mut(),
            connection: Some(connection),
        }
    }

    pub(super) fn log(&self) -> *mut c_void {
        assert!(!self.backend.is_null());
        self.backend
    }

    pub(super) fn count(&self) -> u32 {
        // SAFETY: Submission has returned, so the offline record count is stable.
        unsafe { v3d::window::submissions(self.log()) }
    }

    pub(super) fn no_sync(&self, index: u32, handle: u32) -> Option<bool> {
        // SAFETY: Only submitted handles and their mask are inspected between draws.
        unsafe { v3d::window::no_sync(self.log(), index, handle) }
    }

    pub(super) fn image(
        &self,
        name: &CStr,
        width: u32,
        height: u32,
        pitch: u32,
        bpp: u32,
        bytes: u32,
    ) -> Option<Image> {
        // SAFETY: Keep the original workload's allocations resident across
        // submissions. Conversion buffers alone are retired after their flush.
        let buffer = unsafe { v3d::create_buffer(self.device, bytes, name, true) };
        if buffer.is_null() {
            return None;
        }
        // SAFETY: The driver just published the mapped allocation.
        let (handle, va) = unsafe { v3d::window::identity(buffer) };
        Some(Image {
            buffer,
            surface: Source {
                reference: SurfaceRef {
                    handle,
                    surface_id: 0,
                },
                va,
                width,
                height,
                pitch,
                bpp,
                len: bytes,
                ..Source::default()
            },
        })
    }

    fn square(&self, name: &CStr) -> Option<Image> {
        self.image(name, 64, 64, 256, 4, 64 * 256)
    }

    pub(super) fn clear(&self, target: &Source, color: [f32; 4]) -> bool {
        // SAFETY: The target BO remains live through completion. The locked
        // clear copies all four values before returning.
        unsafe {
            submit_clear(
                entry_ffi::draw_ops(),
                self.connection.unwrap_or(0),
                target,
                &color,
            )
        }
    }

    fn take(&self, target: &Source) -> bool {
        // SAFETY: The initialized descriptor remains readable throughout the lock.
        unsafe { entry_ffi::take_clear(target) != 0 }
    }

    pub(super) fn draw(
        &self,
        target: &Source,
        texture: Option<&Source>,
        bounds: [f32; 4],
        uv: f32,
        color: [f32; 4],
    ) -> i32 {
        let [x0, y0, x1, y1] = bounds;
        let [r, g, b, a] = color;
        let vertices = [
            (x0, y0, 0., 0.),
            (x1, y0, uv, 0.),
            (x0, y1, 0., uv),
            (x1, y1, uv, uv),
        ]
        .map(|(x, y, u, v)| [x, y, u, v, u, v, r, g, b, a]);
        let draw = ClientDraw {
            dst: target.clone(),
            fs: if texture.is_some() { 2 } else { 1 },
            blend: texture.is_some().into(),
            textures: [texture.cloned().unwrap_or_default(), Source::default()],
            clip_x1: target.width as i32,
            clip_y1: target.height as i32,
            verts: vertices.as_ptr().cast(),
            count: 4,
            strip: 1,
            ..ClientDraw::default()
        };
        // SAFETY: The descriptors and strip stay live during staging. All
        // textures are GPU-backed, including rejected second-level layouts.
        unsafe { submit(entry_ffi::draw_ops(), 0, from_ref(&draw).cast(), null_mut()) }
    }

    pub(super) fn clear_and_sync(&self) -> bool {
        let (Some(a), Some(b), Some(t)) = (
            self.square(c"fold_a"),
            self.square(c"fold_b"),
            self.square(c"fold_t"),
        ) else {
            println!("FAIL clearfold BOs");
            return false;
        };
        let (a, b, mut t) = (a.surface, b.surface, t.surface);
        let red = [1., 0., 0., 1.];
        let draw = |target, texture| self.draw(target, texture, [8., 8., 40., 40.], 64., red);
        let mut passed = true;
        let start = self.count();
        self.clear(&a, [0.; 4]);
        draw(&b, None);
        draw(&a, None);
        entry_ffi::flush_shared();
        let first = self.count();
        if first - start != 2 {
            println!(
                "FAIL clearfold: clear A, draw B, draw A gave {} jobs (want 2)",
                first - start
            );
            passed = false;
        }

        self.clear(&a, [0.; 4]);
        draw(&b, Some(&a));
        entry_ffi::flush_shared();
        let second = self.count();
        if second - first != 2
            || self.no_sync(first, b.reference.handle).is_some()
            || self.no_sync(first + 1, b.reference.handle).is_none()
        {
            println!(
                "FAIL clearfold: a sampled cleared target must be cleared first ({} jobs)",
                second - first
            );
            passed = false;
        }
        self.clear(&a, [0.; 4]);
        entry_ffi::flush_shared();
        if self.count() - second != 1 {
            println!(
                "FAIL clearfold: a held clear was not flushed ({} jobs)",
                self.count() - second
            );
            passed = false;
        }

        for held in 0..2 {
            let before = self.count();
            self.clear(&a, [0.; 4]);
            if held != 0 {
                draw(&b, None);
            }
            let replies = [self.take(&b), self.take(&a), self.take(&a)];
            entry_ffi::flush_shared();
            let jobs = self.count() - before;
            if replies != [false, true, false] || jobs != held {
                let [other, first, second] = replies.map(u32::from);
                println!(
                    "FAIL clearfold: taken clear ({held}): {other} {first} {second}, {jobs} jobs"
                );
                passed = false;
            }
        }
        self.clear(&a, red);
        if self.take(&a) {
            println!("FAIL clearfold: a coloured clear was handed over");
            passed = false;
        }
        entry_ffi::flush_shared();

        let mut bits = [0; 3];
        for (i, generation) in [77, 77, 78].into_iter().enumerate() {
            t.generation = generation;
            let at = self.count();
            self.draw(&b, Some(&t), [8., 8., 40., 40.], 64., red);
            entry_ffi::flush_shared();
            if self.count() == at + 1
                && let Some(bit) = self.no_sync(at, t.reference.handle)
            {
                bits[i] = u32::from(bit);
            } else {
                println!("FAIL synctrack: job {i} not encoded");
                passed = false;
            }
        }
        if bits != [0, 1, 0] {
            let [a, b, c] = bits;
            println!("FAIL synctrack: no-sync bits {a} {b} {c} (want 0 1 0)");
            passed = false;
        }
        println!(
            "clearfold/synctrack: {}",
            if passed {
                "6 clear-fold + 3 sync cases checked"
            } else {
                "FAILED"
            }
        );
        passed
    }

    pub(super) fn mip_levels(&self) -> bool {
        let (Some(target), Some(chain)) = (
            self.square(c"mip_target"),
            self.image(c"mip_chain", 32, 32, 128, 4, 256 * 64 + 128 * 32 + 64 * 16),
        ) else {
            println!("FAIL mip level BOs");
            return false;
        };
        let mut texture = Source {
            offset: 256 * 64,
            normalized: 1,
            linear: 1,
            next_width: 16,
            next_height: 16,
            next_pitch: 64,
            next_offset: 128 * 32,
            next_mix: 0.4,
            ..chain.surface
        };
        let draw =
            |tex: &Source| self.draw(&target.surface, Some(tex), [0., 0., 24., 24.], 1., [1.; 4]);
        let jobs = self.count();
        let mut passed = draw(&texture) == 1;
        entry_ffi::flush_shared();
        passed &= self.count() == jobs + 1;
        texture.next_offset += 4; // Last row exceeds the BO.
        passed &= draw(&texture) == 0;
        texture.next_offset -= 4;
        texture.next_pitch = 60; // Rows overlap.
        passed &= draw(&texture) == 0;
        texture.next_pitch = 64;
        texture.normalized = 0; // Texel coordinates belong to one level.
        passed &= draw(&texture) == 0;
        entry_ffi::flush_shared();
        println!(
            "{} pictures between two mip levels",
            if passed { "PASS" } else { "FAIL" }
        );
        passed
    }
}
