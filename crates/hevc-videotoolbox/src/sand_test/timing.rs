//! Benchmark real IOSurface-backed 420v and x420 buffers on macOS.

use super::engine_client::{Planes, Sand};
use super::{randomize, sand_ffi};

const SETS: usize = 8;
const ROUNDS: usize = 240;

pub(super) fn run() {
    let (numer, denom) = native::timebase();
    for (width, height) in [(1920, 1080), (3840, 2160)] {
        for depth in [8, 10] {
            // Rotate more data than the caches hold, as in playback.
            let mut frames: [_; SETS] =
                core::array::from_fn(|_| native::Frame::new(width, height, depth));
            for band in [height, 64] {
                for frame in &mut frames {
                    frame.convert(band, false);
                }
                let mut ms = [0.0; ROUNDS];
                for (i, elapsed) in ms.iter_mut().enumerate() {
                    let ticks = frames[i % SETS].convert(band, true);
                    *elapsed = ticks as f64 * numer as f64 / denom as f64 / 1e6;
                }
                ms.sort_unstable_by(f64::total_cmp);
                println!(
                    "  {width}x{height} {depth:2} bit, bands of {band:4} rows: median {:.3} ms, 95% below {:.3} ms (one thread, {SETS} pictures, {ROUNDS} rounds)",
                    ms[ROUNDS / 2],
                    ms[ROUNDS * 95 / 100]
                );
            }
        }
    }
}

#[allow(
    unsafe_code,
    reason = "Own CoreFoundation objects and convert locked CoreVideo pixel buffers using Mach time"
)]
mod native {
    use super::*;
    use core::ffi::c_void;
    use core::ptr::{null, null_mut};

    type Object = *const c_void;
    type PixelBuffer = *mut c_void;

    // SAFETY: mach/mach_time.h uses two consecutive u32 timebase fields.
    unsafe extern "C" {
        fn mach_timebase_info(info: *mut [u32; 2]) -> i32;
        safe fn mach_absolute_time() -> u64;
    }

    pub(super) fn timebase() -> (u32, u32) {
        let mut info = [0; 2];
        // SAFETY: The output slot holds numer and denom for this call.
        assert_eq!(unsafe { mach_timebase_info(&mut info) }, 0);
        (info[0], info[1])
    }

    // SAFETY: CFDictionary.h and CFBase.h. Only the addresses of the SDK
    // callback tables are used, exactly as in provider_ffi.rs.
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFTypeDictionaryKeyCallBacks: u8;
        static kCFTypeDictionaryValueCallBacks: u8;
        fn CFDictionaryCreate(
            allocator: Object,
            keys: *const Object,
            values: *const Object,
            count: isize,
            key_callbacks: Object,
            value_callbacks: Object,
        ) -> Object;
        fn CFRelease(value: Object);
    }

    // SAFETY: CVPixelBuffer.h uses size_t dimensions and plane indices,
    // FourCharCode formats, CVOptionFlags locks and a retained Create result.
    #[link(name = "CoreVideo", kind = "framework")]
    unsafe extern "C" {
        static kCVPixelBufferIOSurfacePropertiesKey: Object;
        fn CVPixelBufferCreate(
            allocator: Object,
            width: usize,
            height: usize,
            format: u32,
            attributes: Object,
            buffer: *mut PixelBuffer,
        ) -> i32;
        fn CVPixelBufferLockBaseAddress(buffer: PixelBuffer, flags: u64) -> i32;
        fn CVPixelBufferUnlockBaseAddress(buffer: PixelBuffer, flags: u64) -> i32;
        fn CVPixelBufferGetBaseAddressOfPlane(buffer: PixelBuffer, plane: usize) -> *mut u8;
        fn CVPixelBufferGetBytesPerRowOfPlane(buffer: PixelBuffer, plane: usize) -> usize;
    }

    struct Owned(Object);

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: Each owner consumes a single non-null Create result.
            unsafe { CFRelease(self.0) }
        }
    }

    fn surface_attributes() -> Owned {
        // SAFETY: The empty dictionary needs no key or value arrays. The
        // outer dictionary retains this value and the SDK's immortal key.
        unsafe {
            let empty = CFDictionaryCreate(null(), null(), null(), 0, null(), null());
            assert!(!empty.is_null());
            let properties = Owned(empty);
            let attributes = CFDictionaryCreate(
                null(),
                &raw const kCVPixelBufferIOSurfacePropertiesKey,
                &properties.0,
                1,
                (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
                (&raw const kCFTypeDictionaryValueCallBacks).cast(),
            );
            assert!(!attributes.is_null());
            Owned(attributes)
        }
    }

    struct Locked<'a> {
        buffer: &'a mut Owned,
    }

    impl Drop for Locked<'_> {
        fn drop(&mut self) {
            // SAFETY: Each guard follows a successful write lock with flags zero.
            unsafe { CVPixelBufferUnlockBaseAddress(self.buffer.0.cast_mut(), 0) };
        }
    }

    pub(super) struct Frame {
        pixel_buffer: Owned,
        picture: Sand,
        input: Box<[u8]>,
    }

    impl Frame {
        pub(super) fn new(width: u32, height: u32, depth: u32) -> Self {
            let rows = height.next_multiple_of(64);
            let columns = width.div_ceil(if depth == 8 { 128 } else { 96 });
            let pitch = rows * 192;
            let mut input = vec![0; columns as usize * pitch as usize].into_boxed_slice();
            randomize(&mut input);
            let picture = Sand {
                base: null(),
                bytes: input.len(),
                pitch,
                chroma: rows * 128,
                depth,
                x: 0,
                y: 0,
                width,
                height,
            };
            let format = u32::from_be_bytes(if depth == 8 { *b"420v" } else { *b"x420" });
            let attributes = surface_attributes();
            let mut buffer = null_mut();
            // SAFETY: The immutable dictionary and writable result slot remain
            // live throughout creation. Success transfers one buffer reference.
            let status = unsafe {
                CVPixelBufferCreate(
                    null(),
                    width as usize,
                    height as usize,
                    format,
                    attributes.0,
                    &mut buffer,
                )
            };
            assert_eq!(status, 0);
            assert!(!buffer.is_null());
            Self {
                pixel_buffer: Owned(buffer),
                picture,
                input,
            }
        }

        pub(super) fn convert(&mut self, band: u32, measure: bool) -> u64 {
            assert!(band > 0);
            let buffer = self.pixel_buffer.0.cast_mut();
            // SAFETY: This frame exclusively owns the live two-plane buffer.
            assert_eq!(unsafe { CVPixelBufferLockBaseAddress(buffer, 0) }, 0);
            let _lock = Locked {
                buffer: &mut self.pixel_buffer,
            };
            // SAFETY: Both 420v and x420 have planes 0 and 1. Their writable
            // addresses and byte strides are valid until the guard unlocks.
            let planes = unsafe {
                Planes {
                    plane: [0, 1].map(|k| CVPixelBufferGetBaseAddressOfPlane(buffer, k).cast()),
                    stride: [0, 1].map(|k| CVPixelBufferGetBytesPerRowOfPlane(buffer, k)),
                }
            };
            let p = Sand {
                base: self.input.as_ptr(),
                ..self.picture
            };
            let start = mach_absolute_time();
            let mut y = 0;
            while y < p.height {
                let end = p.height.min(y.saturating_add(band));
                // SAFETY: The initialized picture and two locked, disjoint
                // planes have matching dimensions and survive every band.
                assert!(unsafe { sand_ffi::convert(&p, &planes, y, end) });
                y = end;
            }
            if measure {
                mach_absolute_time() - start
            } else {
                0
            }
        }
    }
}
