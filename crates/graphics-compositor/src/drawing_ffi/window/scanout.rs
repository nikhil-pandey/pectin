//! Decode each job before another submission can reuse its command lists.
use super::offline::Gpu;
use super::{entry_ffi, v3d};
use crate::drawing_ffi::Source;
use crate::geometry::Rect;
use core::ptr::from_ref;
use std::println;

impl Gpu {
    fn pair(&self, src: &Source, scan: &Source) {
        // SAFETY: Both allocations survive every queued use of the pair.
        unsafe { entry_ffi::pair(src, scan) }
    }

    fn present(&self, src: &Source, handle: u32, damage: &[Rect]) -> bool {
        // SAFETY: The layout and damage prefix remain live through submission.
        unsafe {
            entry_ffi::present(
                from_ref(src).cast(),
                handle,
                damage.as_ptr(),
                damage.len() as i32,
            ) != 0
        }
    }

    fn copy(&self, src: &Source, scan: &Source, damage: &[Rect]) -> bool {
        // SAFETY: Both surfaces and the entire supplied damage list are
        // initialized. Size mismatches must be rejected before rendering.
        unsafe {
            entry_ffi::copy_tiles(
                from_ref(src).cast(),
                from_ref(scan).cast(),
                damage.as_ptr(),
                damage.len() as i32,
            ) != 0
        }
    }

    fn decode(&self, at: u32) -> Option<v3d::window::Scanout> {
        // SAFETY: The comparison just flushed and still owns all mapped BOs.
        unsafe { v3d::window::scanout(self.device, self.backend, at) }
    }

    pub(super) fn scanout_copy(&self) -> bool {
        const PITCH: u32 = 1920 * 4;
        let (Some(fb), Some(back)) = (
            self.image(c"display surface", 1920, 1080, PITCH, 4, PITCH * 1080),
            self.image(c"scanout", 1920, 1080, PITCH + 64, 4, (PITCH + 64) * 1080),
        ) else {
            println!("FAIL scanout copy BOs");
            return false;
        };
        let src = fb.surface;
        let scan = back.surface;
        let handle = scan.reference.handle;
        let far = [
            Rect {
                x0: 10,
                y0: 10,
                x1: 20,
                y1: 20,
            },
            Rect {
                x0: 1900,
                y0: 1000,
                x1: 1920,
                y1: 1080,
            },
        ];
        let near = &far[..1];
        let bounds = [8., 8., 40., 40.];
        let draw = || self.draw(&src, None, bounds, 1., [1.; 4]) != 0;
        let mut passed = true;
        let mut at = self.count();
        macro_rules! expect {
            ($condition:expr) => {
                if !$condition {
                    println!(
                        "FAIL scanout copy line {}: {}",
                        line!(),
                        stringify!($condition)
                    );
                    passed = false;
                }
            };
        }
        macro_rules! next {
            () => {{
                entry_ffi::flush_shared();
                at += 1;
                expect!(self.count() == at);
                let stats = self.decode(at - 1);
                expect!(stats.is_some());
                stats.unwrap_or_default()
            }};
        }

        expect!(draw() && !self.present(&src, handle, near));
        let stats = next!();
        expect!(stats.stores == 1 && self.no_sync(at - 1, handle).is_none());
        let one = stats.supertiles;
        self.pair(&src, &scan);
        expect!(!self.present(&src, handle, near));

        draw();
        expect!(!self.present(&src, handle + 1000, near) && !self.present(&src, handle, &[]));
        expect!(self.present(&src, handle, near) && !self.present(&src, handle, near));
        let stats = next!();
        expect!(stats.loads == 1 && stats.first_load == src.va);
        expect!(stats.stores == 2 && stats.targets == [src.va, scan.va] && stats.supertiles == one);

        // A draw following the presentation starts a fresh picture.
        draw();
        expect!(self.present(&src, handle, near));
        draw();
        at += 1;
        let stats = next!();
        expect!(stats.stores == 1 && self.no_sync(at - 1, handle).is_none());

        draw();
        expect!(self.present(&src, handle, &far));
        let stats = next!();
        expect!(
            stats.stores == 2 && stats.supertiles > one && stats.supertiles < 8 && stats.draws == 1
        );

        // Opaque replacement and a clear both avoid a load.
        self.draw(&src, None, [0., 0., 1920., 1080.], 1., [1.; 4]);
        expect!(self.present(&src, handle, &far));
        let stats = next!();
        expect!(stats.loads == 0 && stats.stores == 2);
        self.clear(&src, [0., 0., 0., 1.]);
        draw();
        expect!(self.present(&src, handle, near));
        let stats = next!();
        expect!(stats.loads == 0 && stats.stores == 2 && stats.supertiles > 100);

        // SAFETY: No command remains pending on the registered pair.
        unsafe { entry_ffi::forget(handle) };
        draw();
        expect!(!self.present(&src, handle, near));
        let stats = next!();
        expect!(stats.stores == 1);

        // A standalone tile copy must neither absorb preceding work nor
        // allow a later draw to join its job.
        expect!(self.copy(&src, &scan, &far));
        let stats = next!();
        expect!(stats.loads == 1 && stats.first_load == src.va && stats.draws == 0);
        expect!(
            stats.stores == 1
                && stats.targets[0] == scan.va
                && stats.supertiles > one
                && stats.supertiles < 8
        );
        draw();
        expect!(self.copy(&src, &scan, near));
        at += 1;
        let stats = next!();
        expect!(stats.draws == 0 && stats.stores == 1 && stats.targets[0] == scan.va);
        expect!(self.copy(&src, &scan, near));
        draw();
        at += 1;
        let stats = next!();
        expect!(stats.draws == 1 && stats.stores == 1 && stats.targets[0] == src.va);

        let mut other = scan.clone();
        other.height -= 1;
        expect!(
            !self.copy(&src, &other, near)
                && !self.copy(&src, &src, near)
                && !self.copy(&src, &scan, &[])
        );
        entry_ffi::flush_shared();
        expect!(self.count() == at);
        println!(
            "scanout copy: {}",
            if passed {
                "stores, loads and damage checked"
            } else {
                "FAILED"
            }
        );
        passed
    }

    pub(super) fn scanout_conversion(&self) -> bool {
        macro_rules! check {
            ($condition:expr) => {
                if !$condition {
                    println!(
                        "FAIL scanout conversion line {}: {}",
                        line!(),
                        stringify!($condition)
                    );
                    return false;
                }
            };
        }
        const PITCH: u32 = 640 * 8;
        const SCAN: u32 = 640 * 4 + 64;
        let (Some(fb), Some(back)) = (
            self.image(c"half display", 640, 480, PITCH, 8, PITCH * 480 + 64),
            self.image(c"scanout", 640, 480, SCAN, 4, SCAN * 480 + 128),
        ) else {
            println!("FAIL scanout conversion BOs");
            return false;
        };
        let src = Source {
            fmt: 5,
            offset: 64,
            ..fb.surface
        };
        let scan = Source {
            offset: 128,
            ..back.surface
        };
        let handle = scan.reference.handle;
        let damage = [
            Rect {
                x0: 16,
                y0: 16,
                x1: 28,
                y1: 28,
            },
            Rect {
                x0: 628,
                y0: 468,
                x1: 640,
                y1: 480,
            },
        ];
        let near = &damage[..1];
        let draw = || self.draw(&src, None, [8., 8., 40., 40.], 1., [0.35, 0.45, 0.65, 0.85]) != 0;
        check!(draw());
        self.pair(&src, &scan);
        check!(!self.present(&src, handle, near));
        entry_ffi::flush_shared();

        // Cover a compact page, a split stream, two full-size buffers and
        // a clear whose conversion is submitted as the pair is released.
        let mut near_tiles = 0;
        for (i, prior) in [1, 4, 8, 0].into_iter().enumerate() {
            let at = self.count();
            for _ in 0..prior {
                check!(draw());
            }
            if prior == 0 {
                check!(self.clear(&src, [0.; 4]));
            }
            check!(!self.present(&src, handle + 1000, near));
            check!(!self.present(&src, handle, &[]));
            check!(self.present(&src, handle, if i == 0 { near } else { &damage }));
            check!(!self.present(&src, handle, near));
            if prior != 0 {
                entry_ffi::flush_shared();
            } else {
                // SAFETY: Forget synchronously flushes the still-live conversion pair.
                unsafe { entry_ffi::forget(handle) };
            }
            check!(self.count() == at + 1);
            let Some(stats) = self.decode(at) else {
                println!("FAIL scanout conversion validation");
                return false;
            };
            check!(stats.draws == prior + 1 && stats.shaders == stats.draws);
            check!(
                stats.stores == 2 && stats.targets == [src.va + src.offset, scan.va + scan.offset]
            );
            if prior == 0 {
                check!(stats.loads == 0);
            } else {
                check!(stats.loads == 1 && stats.first_load == src.va + src.offset);
            }
            if i == 0 {
                near_tiles = stats.supertiles;
            } else {
                check!(stats.supertiles > near_tiles);
            }
        }
        check!(draw() && !self.present(&src, handle, near));
        entry_ffi::flush_shared();
        // SAFETY: The pair was released and its last draw has been flushed.
        unsafe {
            v3d::destroy_buffer(self.device, back.buffer);
            v3d::destroy_buffer(self.device, fb.buffer);
        }
        println!("PASS RGBA16F scanout conversion, stream boundaries and damage");
        true
    }
}
