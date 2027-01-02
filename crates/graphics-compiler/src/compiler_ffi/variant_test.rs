//! Compare the complete compute variant before V3D compilation, including
//! failed cache entries. Based on tests/graphics/test_variant_nir.c at 678702a4.
use super::{Pipeline, Usage, VariantKey, cache, free, metadata::Storage};
use crate::compiler::variant;
use crate::sampling_nir::fixture::{pectin_fixture_device, serialize};
use crate::texture::format;
use core::ffi::{CStr, c_void};
use core::ptr;
use pectin_graphics_air::compiler::Info;
use pectin_graphics_v3d::compiler::OfflineDevice;

mod inputs;

type Ptr = *mut c_void;

/// # Safety
/// Retain both compiled cache entries through the complete observation.
unsafe fn same_state(a: Ptr, b: Ptr) -> bool {
    // SAFETY: Successful lookups return live nodes in separate caches.
    // Compare every unit, including the unused slots, and both fetch masks.
    unsafe {
        let a = &*a.cast::<cache::Node>();
        let b = &*b.cast::<cache::Node>();
        a.units == b.units
            && a.fetches == b.fetches
            && a.unit_count == b.unit_count
            && a.uneven == b.uneven
    }
}

#[derive(Default, PartialEq)]
struct Capture {
    bytes: Vec<u8>,
    mask: u32,
}

impl Capture {
    /// # Safety
    /// Transfer one private, fully lowered Mesa shader before compilation.
    unsafe fn record(&mut self, shader: Ptr, mask: u32) {
        assert!(!shader.is_null() && self.bytes.is_empty());
        // SAFETY: This offline compiler takes ownership of the clone. The
        // serializer copies its output before we release the root.
        unsafe {
            crate::nir_ffi::validate(shader, c"capture");
            self.bytes = serialize(shader);
            self.mask = mask;
            crate::nir_ffi::ralloc_free(shader);
        }
    }
}

struct Cache {
    pipeline: Box<Storage>,
    error: [u8; 512],
    capture: Capture,
}

impl Cache {
    fn new(shader: Ptr, buffers: u32, imageblock: bool) -> Self {
        let (base, bytes) = if imageblock { (512, 4) } else { (0, 0) };
        // The two caches share the immutable template throughout this case.
        let pipeline = Box::new(Storage {
            metadata: Pipeline {
                template: shader,
                info: Info::compute_fixture(buffers, base, bytes),
                name: [0; 128],
                usage: Usage::default(),
            },
            exact: 0xffff & !(1 << 3),
            variants: ptr::null_mut(),
            count: 0,
        });
        Self {
            pipeline,
            error: [0; 512],
            capture: Capture::default(),
        }
    }

    fn message(&self) -> &CStr {
        CStr::from_bytes_until_nul(&self.error).expect("terminated compiler diagnostic")
    }

    fn reference(&mut self, key: &VariantKey, cached: bool) -> Ptr {
        let mut output = ptr::null_mut();
        self.error[0] = 0;
        // SAFETY: This cache owns an independent pipeline and the complete
        // reference request. The capture must consume the clone on a miss
        // and must never run again for a cached success or rejection.
        unsafe {
            let mut cursor = cache::Cursor::new();
            let request = cursor.request(
                (&raw mut *self.pipeline).cast(),
                key,
                self.error.as_mut_ptr().cast(),
                self.error.len(),
                &mut output,
            );
            request.reference(key, cache::operations(), |shader, mask| {
                assert!(!cached, "reference cache hit attempted to compile again");
                self.capture.record(shader, mask);
            })
        }
    }

    fn resolve(&mut self, key: &VariantKey, cached: bool) -> Ptr {
        let mut entry = ptr::null_mut();
        self.error[0] = 0;
        // SAFETY: The fixture owns its device, template, cache and result
        // exclusively through this synchronous lookup. The native context
        // retains the key and output only for the request. Capture consumes
        // the clone and leaves the zero-initialized program fields intact.
        unsafe {
            let mut cursor = cache::Cursor::new();
            let request = cursor.request(
                (&raw mut *self.pipeline).cast(),
                key,
                self.error.as_mut_ptr().cast(),
                self.error.len(),
                &mut entry,
            );
            request.resolve_with(key, cache::operations(), |target| {
                assert!(!cached, "cache hit attempted to compile again");
                let (shader, mask) = target.into_capture();
                self.capture.record(shader, mask);
                true
            });
        }
        entry
    }

    fn finish(self) {
        assert_eq!(self.pipeline.count, 1);
        // SAFETY: Both lookups are complete. The single calloc-allocated
        // node owns no hardware resources, even on a successful capture.
        unsafe { free(self.pipeline.variants) };
    }
}

#[derive(Default)]
struct Counts {
    total: usize,
    shaders: usize,
    bytes: usize,
    hits: usize,
    packed: usize,
    offsets: usize,
}

impl Counts {
    fn check(&mut self, shader: Ptr, key: &mut VariantKey, number: u32, tg: bool) {
        let buffers = if tg {
            key.lengths[0] = 512;
            key.lengths[2] = 64;
            key.lengths[30] = 16;
            0x4000_0005
        } else {
            0
        };
        let mut original = Cache::new(shader, buffers, key.width != 0);
        let mut port = Cache::new(shader, buffers, key.width != 0);
        let a = original.reference(key, false);
        let b = port.resolve(key, false);
        let bytes = original.capture.bytes.len();
        // SAFETY: Successful lookups return live nodes. Observe every
        // texture unit, including unused slots, before either cache is freed.
        let states = a.is_null() || (!b.is_null() && bytes != 0 && unsafe { same_state(a, b) });
        assert!(
            a.is_null() == b.is_null()
                && original.message() == port.message()
                && original.capture == port.capture
                && states,
            "variant mismatch n={number} {} local {:?} status {}/{} bytes {bytes}/{} err {:?}/{:?}",
            self.total,
            key.local,
            !a.is_null(),
            !b.is_null(),
            port.capture.bytes.len(),
            original.message(),
            port.message()
        );
        if !a.is_null() {
            self.shaders += 1;
            self.bytes += bytes;
        }
        assert_eq!(a, original.reference(key, true));
        assert_eq!(b, port.resolve(key, true));
        assert_eq!(original.message(), port.message());
        original.finish();
        port.finish();
        self.hits += 1;
        self.total += 1;
    }
}

fn masks() -> usize {
    let mut count = 0;
    for format in 0..=u8::MAX {
        let keys = core::array::from_fn(|slot| format.wrapping_add(slot as u8));
        for n in 0..256u32 {
            let exact = n.wrapping_mul(2_654_435_761);
            let writes = if n % 3 == 0 { 0x5012 } else { 0 };
            let raster = if n % 5 == 0 { 0x8821 } else { 0 };
            let expected = cache::reference::forbidden(&keys, exact, writes, raster);
            assert_eq!(expected, variant::forbidden(&keys, exact, writes, raster));
            count += 1;
        }
    }
    count
}

// SAFETY: Sole process entry point for the variant comparison.
#[unsafe(export_name = "main")]
extern "C" fn run() -> i32 {
    // SAFETY: The process exclusively owns the offline device until the
    // complete comparison, including every cache lookup, has finished.
    let Some(device) = (unsafe { OfflineDevice::open(pectin_fixture_device()) }) else {
        return 1;
    };
    let mut counts = Counts::default();
    counts.groups();
    counts.placement();
    counts.packing();
    counts.textures();
    let masks = masks();
    println!(
        "PASS {} variants, {} serialized ({} bytes), {} rejections, {} cache hits, {} packed, {} offsets, {masks} masks",
        counts.total,
        counts.shaders,
        counts.bytes,
        counts.total - counts.shaders,
        counts.hits,
        counts.packed,
        counts.offsets
    );
    drop(device);
    0
}
