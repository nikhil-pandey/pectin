//! Compare the complete compute variant before V3D compilation, including
//! failed cache entries. Based on tests/graphics/test_variant_nir.c at 678702a4.
use super::{VariantKey, cache, free};
use crate::compiler::variant;
use crate::sampling_nir::fixture::{pectin_fixture_device, serialize};
use crate::texture::format;
use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;
use core::ptr;
use pectin_graphics_v3d::compiler::OfflineDevice;

mod inputs;

type Ptr = *mut c_void;

#[derive(PartialEq)]
#[repr(C)]
struct State {
    units: [[u8; 2]; 16],
    fetches: [u32; 2],
    count: u32,
    uneven: bool,
}

const _: () = {
    assert!(size_of::<State>() == 48 && align_of::<State>() == 4);
    assert!(offset_of!(State, units) == 0 && offset_of!(State, fetches) == 32);
    assert!(offset_of!(State, count) == 40 && offset_of!(State, uneven) == 44);
};

// SAFETY: compiler_abi.c lends a stationary request context and its native
// operations. The independent reference uses the same pipeline and key
// layouts. Each compiled shader clone is a separate Mesa ralloc root.
unsafe extern "C" {
    fn pectin_variant_new(shader: Ptr, buffers: u32, base: u32, bytes: u32, exact: u32) -> Ptr;
    fn pectin_variant_ops() -> &'static cache::Ops;
    fn pectin_variant_request(
        pipeline: Ptr,
        key: *const VariantKey,
        error: *mut c_char,
        capacity: usize,
        output: *mut Ptr,
    ) -> cache::Request;
    fn pectin_variant_reference(
        pipeline: Ptr,
        key: &VariantKey,
        error: *mut c_char,
        capacity: usize,
        shader: *mut Ptr,
        mask: &mut u32,
    ) -> Ptr;
    fn pectin_variant_state(entry: Ptr) -> State;
    fn pectin_variant_head(pipeline: Ptr, count: &mut u32) -> Ptr;
    fn pectin_fixture_validate(shader: Ptr, label: *const c_char);
    fn ralloc_free(shader: Ptr);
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
            pectin_fixture_validate(shader, c"capture".as_ptr());
            self.bytes = serialize(shader);
            self.mask = mask;
            ralloc_free(shader);
        }
    }
}

struct Cache {
    pipeline: Ptr,
    error: [u8; 512],
    capture: Capture,
}

impl Cache {
    fn new(shader: Ptr, buffers: u32, imageblock: bool) -> Self {
        let (base, bytes) = if imageblock { (512, 4) } else { (0, 0) };
        // SAFETY: check retains the shared immutable template until both
        // caches and all captures have been released.
        let pipeline =
            unsafe { pectin_variant_new(shader, buffers, base, bytes, 0xffff & !(1 << 3)) };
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
        let mut shader = ptr::null_mut();
        let mut mask = 0;
        self.error[0] = 0;
        // SAFETY: This request exclusively owns the reference pipeline. A
        // null capture slot prohibits recompilation on the second lookup.
        let entry = unsafe {
            pectin_variant_reference(
                self.pipeline,
                key,
                self.error.as_mut_ptr().cast(),
                self.error.len(),
                if cached { ptr::null_mut() } else { &mut shader },
                &mut mask,
            )
        };
        if !shader.is_null() {
            // SAFETY: The reference has transferred this clone for capture.
            unsafe { self.capture.record(shader, mask) };
        }
        entry
    }

    fn resolve(&mut self, key: &VariantKey, cached: bool) -> Ptr {
        let mut entry = ptr::null_mut();
        self.error[0] = 0;
        // SAFETY: The fixture owns its device, template, cache and result
        // exclusively through this synchronous lookup. The native context
        // retains the key and output only for the request. Capture consumes
        // the clone and leaves the zero-initialized program fields intact.
        unsafe {
            let request = pectin_variant_request(
                self.pipeline,
                key,
                self.error.as_mut_ptr().cast(),
                self.error.len(),
                &mut entry,
            );
            request.resolve_with(key, pectin_variant_ops(), |target| {
                assert!(!cached, "cache hit attempted to compile again");
                let (shader, mask) = target.into_capture();
                self.capture.record(shader, mask);
                true
            });
        }
        entry
    }

    fn finish(self) {
        let mut count = 0;
        // SAFETY: Both lookups are complete. A successful or failed node
        // belongs to this pipeline and owns no hardware resources.
        unsafe {
            let head = pectin_variant_head(self.pipeline, &mut count);
            assert_eq!(count, 1);
            free(head);
            free(self.pipeline);
        }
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
        let states = a.is_null()
            || (!b.is_null()
                && bytes != 0
                && unsafe { pectin_variant_state(a) == pectin_variant_state(b) });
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
            let mut expected = writes | raster;
            for (slot, &key) in keys.iter().enumerate() {
                if exact & (1 << slot) != 0
                    && key != 0
                    && format::from_key(key).is_some_and(|f| f.inexact != 0)
                {
                    expected |= 1 << slot;
                }
            }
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
